// 移植自 lastseen-rs/crates/overlay/src/paint.rs，来源与改动见扩展 NOTICE.md。
use crate::common::{OverlayTheme, RenderScene};
use crate::overlay::{coverage::Coverage, window::View};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
    core::{Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

type Rgb = [u8; 3];
const PAPER: Rgb = [248, 251, 255];
const INK: Rgb = [6, 13, 22];
const TIP: f32 = 22.0;
const RADIUS: f32 = 12.5;
const STEPS: usize = 180;

struct Style {
    accent: Rgb,
    urgent: Rgb,
    scale: f32,
    stroke: f32,
    panel: f32,
}

impl Style {
    fn of(theme: OverlayTheme) -> Self {
        match theme {
            OverlayTheme::TacticalGhost => Self {
                accent: [191, 230, 237],
                urgent: [244, 250, 255],
                scale: 1.0,
                stroke: 1.8,
                panel: 0.79,
            },
            OverlayTheme::HighContrastAlert => Self {
                accent: [200, 228, 240],
                urgent: [250, 252, 255],
                scale: 1.16,
                stroke: 2.6,
                panel: 0.96,
            },
            OverlayTheme::MinimalReticle => Self {
                accent: [224, 237, 249],
                urgent: [199, 227, 240],
                scale: 0.8,
                stroke: 1.4,
                panel: 0.65,
            },
        }
    }
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn transform(ctx: &ID2D1DeviceContext, x: f32, y: f32, scale: f32) {
    unsafe {
        ctx.SetTransform(&Matrix3x2 {
            M11: scale,
            M22: scale,
            M31: x,
            M32: y,
            ..Default::default()
        });
    }
}

fn font(factory: &IDWriteFactory, size: f32) -> Result<IDWriteTextFormat> {
    unsafe {
        let format = factory.CreateTextFormat(
            w!("Microsoft YaHei UI"),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        Ok(format)
    }
}

fn diamond(factory: &ID2D1Factory) -> Result<ID2D1PathGeometry> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(point(0.0, -TIP), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(point(TIP, 0.0));
        sink.AddLine(point(0.0, TIP));
        sink.AddLine(point(-TIP, 0.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

fn arc(factory: &ID2D1Factory, step: usize) -> Result<ID2D1PathGeometry> {
    let angle = std::f32::consts::TAU * step as f32 / STEPS as f32;
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(point(0.0, -RADIUS), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: point(angle.sin() * RADIUS, -angle.cos() * RADIUS),
            size: D2D_SIZE_F {
                width: RADIUS,
                height: RADIUS,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if step > STEPS / 2 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(path)
    }
}

struct Label {
    text: String,
    available: f32,
    width: f32,
    layout: IDWriteTextLayout,
}

struct Mark {
    x: f32,
    y: f32,
    color: Rgb,
    alpha: f32,
    remaining: f32,
    ttl: f32,
    debug: bool,
    mini: bool,
}

pub(crate) struct Painter {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    status_font: IDWriteTextFormat,
    number_font: IDWriteTextFormat,
    status: Option<Label>,
    brush: ID2D1SolidColorBrush,
    dashed: ID2D1StrokeStyle,
    diamond: ID2D1PathGeometry,
    arcs: Vec<Option<ID2D1PathGeometry>>,
    numbers: Vec<Option<(u32, IDWriteTextLayout)>>,
}

impl Painter {
    pub fn new(ctx: &ID2D1DeviceContext, factory: &ID2D1Factory) -> Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let dashed = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_CUSTOM,
                    dashOffset: 0.0,
                },
                Some(&[2.8, 2.1]),
            )?;
            Ok(Self {
                factory: factory.clone(),
                status_font: font(&write, 13.0)?,
                number_font: font(&write, 11.0)?,
                write,
                status: None,
                brush: ctx.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?,
                dashed,
                diamond: diamond(factory)?,
                arcs: vec![None; STEPS],
                numbers: vec![None; 128],
            })
        }
    }

    fn ink(&self, [r, g, b]: Rgb, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: alpha.clamp(0.0, 1.0),
            });
        }
        &self.brush
    }

    fn mark(&mut self, ctx: &ID2D1DeviceContext, style: &Style, m: &Mark) -> Result<()> {
        let a = m.alpha;
        let stroke = if m.mini { 3.7 } else { style.stroke };
        unsafe {
            if m.debug {
                let rect = D2D_RECT_F {
                    left: -18.0,
                    top: -9.0,
                    right: 18.0,
                    bottom: 9.0,
                };
                ctx.DrawRectangle(&rect, self.ink(INK, a), stroke + 2.0, None);
                ctx.DrawRectangle(&rect, self.ink(m.color, a), stroke, None);
                return Ok(());
            }
            let ratio = (m.remaining / m.ttl).clamp(0.0, 1.0);
            let ring = if ratio <= 0.25 {
                style.urgent
            } else {
                style.accent
            };
            let dial = D2D1_ELLIPSE {
                point: point(0.0, 0.0),
                radiusX: RADIUS,
                radiusY: RADIUS,
            };
            ctx.DrawGeometry(&self.diamond, self.ink(INK, 0.82 * a), stroke + 2.0, None);
            ctx.DrawGeometry(&self.diamond, self.ink(m.color, a), stroke, &self.dashed);
            ctx.FillEllipse(
                &dial,
                self.ink(if m.mini { m.color } else { INK }, style.panel * a),
            );
            ctx.DrawEllipse(&dial, self.ink(PAPER, 0.23 * a), stroke, None);
            let step = ((ratio * STEPS as f32).round() as usize).clamp(1, STEPS);
            if step == STEPS {
                ctx.DrawEllipse(&dial, self.ink(ring, a), stroke, None);
            } else {
                if self.arcs[step].is_none() {
                    self.arcs[step] = Some(arc(&self.factory, step)?);
                }
                if let Some(path) = &self.arcs[step] {
                    ctx.DrawGeometry(path, self.ink(ring, a), stroke, None);
                }
            }
            if !m.mini {
                let n = m.remaining.ceil() as u32;
                let slot = n as usize % self.numbers.len();
                if self.numbers[slot]
                    .as_ref()
                    .is_none_or(|(seconds, _)| *seconds != n)
                {
                    let label: Vec<u16> = format!("{n}s").encode_utf16().collect();
                    let layout =
                        self.write
                            .CreateTextLayout(&label, &self.number_font, 27.0, 22.0)?;
                    if label.len() > 3 {
                        layout.SetFontSize(
                            33.0 / label.len() as f32,
                            DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: label.len() as u32,
                            },
                        )?;
                    }
                    self.numbers[slot] = Some((n, layout));
                }
                if let Some((_, text)) = &self.numbers[slot] {
                    ctx.DrawTextLayout(
                        point(-13.5, -11.0),
                        text,
                        self.ink(PAPER, a),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }
        }
        Ok(())
    }

    fn pill(
        &mut self,
        ctx: &ID2D1DeviceContext,
        text: &str,
        scale: f32,
        style: &Style,
        bounds: &mut Coverage,
        width: u32,
    ) -> Result<()> {
        const HEIGHT: f32 = 28.0;
        const MARGIN: f32 = 12.0;
        let available = width as f32 / scale - 2.0 * MARGIN - 32.0;
        if available < 1.0 || text.is_empty() {
            return Ok(());
        }
        unsafe {
            if self
                .status
                .as_ref()
                .is_none_or(|l| l.text != text || l.available != available)
            {
                let layout = self.write.CreateTextLayout(
                    &text.encode_utf16().collect::<Vec<_>>(),
                    &self.status_font,
                    available,
                    HEIGHT,
                )?;
                let mut measured = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut measured)?;
                let width = (measured.width.ceil() + 2.0).min(available);
                layout.SetMaxWidth(width)?;
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
                self.status = Some(Label {
                    text: text.to_owned(),
                    width,
                    available,
                    layout,
                });
            }
            let Some(label) = &self.status else {
                return Ok(());
            };
            let pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: label.width + 32.0,
                    bottom: HEIGHT,
                },
                radiusX: HEIGHT / 2.0,
                radiusY: HEIGHT / 2.0,
            };
            let inset = MARGIN * scale;
            if !bounds.add(
                inset,
                inset,
                inset + pill.rect.right * scale,
                inset + HEIGHT * scale,
            ) {
                return Ok(());
            }
            transform(ctx, inset, inset, scale);
            ctx.FillRoundedRectangle(&pill, self.ink(INK, style.panel));
            let dot = D2D1_ELLIPSE {
                point: point(11.5, HEIGHT / 2.0),
                radiusX: 3.0,
                radiusY: 3.0,
            };
            ctx.FillEllipse(&dot, self.ink(style.accent, 1.0));
            ctx.DrawTextLayout(
                point(20.0, 0.0),
                &label.layout,
                self.ink(PAPER, 1.0),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }

    pub fn paint(
        &mut self,
        ctx: &ID2D1DeviceContext,
        scene: &RenderScene,
        view: View,
        elapsed: f32,
    ) -> Result<Vec<[f32; 4]>> {
        let style = Style::of(scene.theme);
        let dpi = view.dpi as f32 / 96.0;
        let scale = dpi * style.scale * scene.marker_scale.clamp(0.5, 3.0);
        let sx = view.width as f32 / scene.width.max(1) as f32;
        let sy = view.height as f32 / scene.height.max(1) as f32;
        let mut bounds = Coverage::new(view.width, view.height);
        let main = scene.markers.iter().map(|m| Mark {
            x: m.x,
            y: m.y,
            color: if m.display_rgb[1] > m.display_rgb[2] {
                [226, 238, 244]
            } else {
                [191, 225, 237]
            },
            alpha: m.alpha,
            remaining: m.remaining_sec - elapsed,
            ttl: m.ttl_sec,
            debug: m.is_active_debug,
            mini: false,
        });
        let mini = scene
            .minimap
            .iter()
            .filter(|_| scene.show_minimap_markers)
            .flat_map(|map| &map.last_seen_markers)
            .map(|m| Mark {
                x: m.cx,
                y: m.cy,
                color: if m.display_rgb[1] > m.display_rgb[2] {
                    [226, 238, 244]
                } else {
                    [191, 225, 237]
                },
                alpha: m.alpha,
                remaining: m.remaining_sec - elapsed,
                ttl: m.ttl_sec,
                debug: false,
                mini: true,
            });
        for mut m in main.chain(mini) {
            m.alpha *= scene.marker_opacity.clamp(0.0, 1.0);
            if !m.x.is_finite()
                || !m.y.is_finite()
                || !m.alpha.is_finite()
                || m.alpha <= 0.0
                || !scale.is_finite()
                || !m.remaining.is_finite()
                || m.remaining <= 0.0
                || !m.ttl.is_finite()
                || m.ttl <= 0.0
                || (m.debug && !scene.show_active_debug)
            {
                continue;
            }
            let (x, y) = (m.x * sx, m.y * sy);
            let s = if m.mini { 0.32 * scale } else { scale };
            let (rx, ry) = if m.debug {
                (21.0, 12.0)
            } else {
                (TIP + 4.0, TIP + 4.0)
            };
            if bounds.add(x - rx * s, y - ry * s, x + rx * s, y + ry * s) {
                transform(ctx, x, y, s);
                self.mark(ctx, &style, &m)?;
            }
        }
        if scene.show_hud_pill {
            self.pill(
                ctx,
                &scene.status_text,
                dpi,
                &style,
                &mut bounds,
                view.width,
            )?;
        }
        transform(ctx, 0.0, 0.0, 1.0);
        Ok(bounds.rects)
    }
}
