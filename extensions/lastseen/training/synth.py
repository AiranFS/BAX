"""基于 src/replay/unit-labels.ts 标牌坐标。仅加载仓库素材和虚构浮窗。"""
import io
import json
import random
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[3]
LOCAL = ROOT / '.local/vision'
ASSETS = ROOT / 'src/replay/unit-label-assets'
COLORS = '0093FF 00BAFF 004BFF 8000FF 00FFFF 00FF67 FF006F FFAA43 FF6A02 FAEB04 F600FF'.split()
NEG = 'terrain village fire exhaust ring pin timer topbar overlay status'.split()


def split_icons():
    atlas = Image.open(ASSETS / 'units.webp').getchannel('A')
    rows = json.loads((ASSETS / 'units.json').read_text(encoding='utf8'))
    icons = {}
    for idx in sorted({v for row in rows.values() for v in row[::2]}):
        x, y = idx % 16 * 104, idx // 16 * 54
        icons[str(idx)] = atlas.crop((x, y, x+104, y+54))
    for p in sorted((ROOT / 'public/unit-icons').glob('*.webp')):
        icons[p.name] = Image.open(p).getchannel('A').resize((104, 54))
    names = list(icons)
    vec = np.stack([np.asarray(icon.resize((52, 27)), np.float32).ravel() for icon in icons.values()])
    lengths = np.linalg.norm(vec, axis=1, keepdims=True)
    assert lengths.min() > 0
    vec /= lengths
    sim = vec @ vec.T
    seen = set()
    splits = [[], []]
    for i in range(len(names)):
        if i in seen:
            continue
        pending = [i]
        while pending:
            k = pending.pop()
            if k in seen:
                continue
            seen.add(k)
            splits[i % 6 == 0].append(k)
            pending.extend(np.flatnonzero(sim[k] >= .975))
    assert sim[np.ix_(*splits)].max() < .975
    return [{names[i]: icons[names[i]] for i in group} for group in splits]


def patch(frame, bbox):
    x0, y0, x1, y1 = bbox
    axis = ((np.arange(48) + .5) / 48 - .5) * 1.2
    xs = np.floor((x0+x1)/2 + axis*(x1-x0)).astype(int)
    ys = np.floor((y0+y1)/2 + axis*(y1-y0)).astype(int)
    tile = np.asarray(frame)[np.ix_(ys.clip(0, frame.height-1), xs.clip(0, frame.width-1))]
    tile[(ys < 0) | (ys >= frame.height)] = 0
    tile[:, (xs < 0) | (xs >= frame.width)] = 0
    return tile.transpose(2, 0, 1)


class Synth:
    def __init__(self, icons, test):
        self.r = random.Random(91027 if test else 59031)
        self.icons = list(icons.values())
        self.r.shuffle(self.icons)
        self.cursor = 0
        self.sprites = {p.stem: Image.open(p).convert('RGBA') for p in ASSETS.glob('*.png')}
        self.maps = [Image.open(p).convert('RGB') for i, p in enumerate(sorted(
            (ROOT / 'public/replay-maps').glob('*/minimap.jpg'))) if (i % 5 == 0) == test]
        name, rect = ('test.png', (16,16,356,390)) if test else ('train.png', (231,0,571,133))
        self.overlay = Image.open(LOCAL / name).convert('RGB').crop(rect)
        assert np.asarray(self.overlay).std() > 12

    def badge(self, image, x, y, w, slot):
        r = self.r
        color = '#' + COLORS[slot]
        scale = w / 56
        selected = r.random() < .13

        def draw(layer, left, top, width, height, tint=None, opacity=1., ratio=1.):
            src = self.sprites[layer] if isinstance(layer, str) else layer
            size = round(width*scale), round(height*scale)
            src = src.resize(size, Image.Resampling.BILINEAR)
            mask = src if src.mode == 'L' else src.getchannel('A')
            if opacity != 1.:
                mask = mask.point(lambda a: a*opacity)
            if ratio < 1.:
                ImageDraw.Draw(mask).rectangle((round(size[0]*ratio), 0, *size), 0)
            a, b = round(x+left*scale), round(y+top*scale)
            image.paste(tint or src.convert('RGB'), (a,b,a+size[0],b+size[1]), mask)

        draw('Label_BG', 0, 0, 56, 44, opacity=r.uniform(.38,.84))
        if selected or r.random() < .12:
            draw('Label_Border', 0, 0, 56, 44, color)
        if r.random() < .11:
            draw('Label_StressGlow', 1, 6, 54, 24, r.choice(['#ffd170','#ff605f']), r.uniform(.1,.6))
        tint = '#f6fff8' if selected else color
        if r.random() < .04:
            draw('Label_SupplyIcon', 8, 8, 40, 40*158/292, tint)
        else:
            icon = self.icons[self.cursor % len(self.icons)]
            self.cursor += 1
            draw(icon, 4.5, 6.5, 47, 24, tint, r.uniform(.75,1.))
        if selected or r.random() < .65:
            draw('Label_HP_Bg', 3, 1, 50, 4)
            draw('Label_HP_Progress', 3, 1, 50, 4, color, ratio=min(1.,r.uniform(.04,1.6)))
            draw('Label_HP_Outline', 3, 1, 50, 4, color)
        if r.random() < .16:
            draw('LabelIcon_Radar', 56, 16.5, 12, 12, '#00ff66')
        for n, dx, dy in [('AimShoot',-1,26), ('AmmoLoad',10,31), ('Optics',34,31), ('Mobility',45,26)]:
            if r.random() < .055:
                draw('LabelIcon_'+n, dx, dy, 12, 12, r.choice(['#ffc04d','#ff5551']))

    def negative(self, image, kind):
        r = self.r
        d = ImageDraw.Draw(image)
        color = '#' + r.choice(COLORS[6:])
        x, y = r.randint(48,80), r.randint(40,70)
        s = r.randint(9,30)
        if kind == 'overlay':
            a = r.randrange(self.overlay.width-128)
            b = r.randrange(self.overlay.height-112)
            image.paste(self.overlay.crop((a,b,a+128,b+112)))
        elif kind == 'topbar':
            d.rectangle((0,y-20,127,y+20),'#341b22')
            d.rectangle((0,y-17,127,y-13),color)
            for i in range(0,125,26):
                d.text((i,y),str(r.randrange(500)),'white' if i%4 else color)
        elif kind == 'timer':
            points = [(x,y-s),(x+s,y),(x,y+s),(x-s,y)]
            d.polygon(points,'#111820',color,2)
            d.ellipse((x-s//2,y-s//2,x+s//2,y+s//2),outline='#77deee')
            d.text((x-5,y-6),str(r.randrange(12))+'s','white')
        elif kind in ('ring','pin'):
            a = s if kind == 'pin' else r.randint(32,115)
            if kind == 'pin':
                d.polygon([(x-9,y),(x+9,y),(x,y+s+10)],'#ff3377')
            d.ellipse((x-a,y-s,x+a,y+s), '#98234c' if kind=='pin' else None,'#ff5087',r.randint(1,6))
            d.text((x-4,y-6),r.choice('ABCDE'),'white')
        elif kind == 'village':
            for _ in range(15):
                a,b = r.randrange(120),r.randrange(104)
                d.rectangle((a,b,a+r.randint(6,27),b+r.randint(4,14)),r.choice(['#903623','#9e8152','#764732']), '#292621')
        elif kind in ('fire','exhaust'):
            if kind == 'exhaust':
                d.line((0,r.randrange(112),x,y),'#e6d9bb',4)
            for _ in range(18 if kind=='fire' else 4):
                a,b = x+r.randint(-12,12), y+r.randint(-9,9)
                d.ellipse((a,b,a+r.randrange(13),b+r.randrange(13)),r.choice(['#fa4810','#ffd451','#ffdbaa']))
            image.paste(image.filter(ImageFilter.GaussianBlur(r.uniform(.4,3))))
        elif kind == 'status':
            d.ellipse((x-s,y-s,x+s,y+s),outline=color,width=2)
            d.line((x-s,y,x+s,y),color,2)
            d.line((x,y-s,x,y+s),color,2)
        else:
            assert kind == 'terrain'

    def hud(self, image, w, mode):
        """合成覆盖层，正负样本共享。随机地图纹理代替头像。"""
        r = self.r
        d = ImageDraw.Draw(image)
        if mode in (0,1):
            gap = r.randint(7,19)
            mid = r.randint(54,74) if mode == 0 else r.choice([25,103])
            bottom = r.randint(74,89) if mode == 0 else r.randint(40,57)
            side = round(.74*w)
            for left in (mid-gap//2-side,mid+gap//2):
                face = r.choice(self.maps).crop((20,20,20+side,20+side))
                face = Image.blend(face,Image.new('RGB',face.size,r.choice(['#611600','#131316','#362914'])),.55)
                image.paste(face,(left,bottom-side))
                d.rectangle((left,bottom-side,left+side,bottom),outline='white',width=2)
                d.text((left+side-15,bottom-14),'AI','#cccccc')
        else:
            top = r.randint(25,44)
            if mode == 2:
                for i in range(5):
                    a = i*25+r.randrange(4)
                    c = r.choice(['#2388cd','#da3c30','#dae9da'])
                    if i < 2:
                        d.rectangle((a,top,a+16,top+16),c)
                    else:
                        d.ellipse((a,top,a+16,top+16),c)
            else:
                port = r.choice(['#21548b','#772623','#434a4d'])
                image.paste(port,(0,top-9,128,top+15),Image.new('L',(128,24),165))
                d.text((r.randint(36,78),top-8),str(r.randrange(1000)),'#eeeeee',font_size=17)
            a = r.randint(8,72)
            b = r.choice([top-7,top+32])
            d.polygon([(a,b),(a+20,b-6),(a+21,b+5),(a+9,b+5),(a+13,b+14)],'#ffd500')
            d.text((a+24,b-5),'+1','#00eb81',font_size=13)

    def sample(self, group):
        r = self.r
        bg = r.choice(self.maps)
        a,b = r.randrange(bg.width-128),r.randrange(bg.height-112)
        image = bg.crop((a,b,a+128,b+112))
        image = Image.blend(image, Image.new('RGB', image.size, r.choice(['#191810','#9aaabe','#30251f'])),r.uniform(.15,.75))
        w = r.randint(43,97)
        h = round(w*44/56)
        x,y = 64-w//2,56-h//2
        hud = group >= 11+len(NEG)
        if hud:
            mode = (group-11-len(NEG)) % 4
            group = (group-11-len(NEG)) // 4
            if mode == 0:
                y += r.randint(-9,8)
        if group < 11:
            if r.random() < .22:
                self.badge(image,x+r.choice([-1,1])*r.randint(8,55),y+r.randint(-32,32),w,r.randrange(11))
            self.badge(image,x,y,w,group)
            label = int(group < 6)
        else:
            if not hud:
                self.negative(image, NEG[group-11])
            label = 2
        if hud:
            self.hud(image,w,mode)
        if r.random() < .25:
            fog = Image.new('L',image.size)
            ImageDraw.Draw(fog).ellipse((a%64-10,b%56-15,110,93),r.randint(35,145))
            image.paste(r.choice(['#090805','#999999']), (0,0,128,112),fog.filter(ImageFilter.GaussianBlur(10)))
        if r.random() < .32:
            buf = io.BytesIO()
            image.save(buf,'JPEG',quality=r.randint(59,96))
            image = Image.open(buf).convert('RGB')
        dx,dy = r.randint(-5,5),r.randint(-6,6)
        return patch(image,(x+dx,y+dy,x+w+dx,y+h+dy)), label


GROUPS = COLORS + NEG + [f'{slot}_{mode}' for slot in COLORS+['empty']
                         for mode in ('gap','side','points','score')]


def dataset(icons, test, include_hud=False):
    gen = Synth(icons,test)
    groups = np.repeat(np.arange(len(COLORS)+len(NEG)), 240 if test else 1600)
    if include_hud:
        extra = np.arange(len(COLORS)+len(NEG),len(GROUPS))
        groups = np.concatenate((groups,np.repeat(extra,80 if test else 600)))
    images = np.empty((len(groups),3,48,48),np.uint8)
    labels = np.empty(len(groups),np.int64)
    for i,g in enumerate(groups):
        images[i],labels[i] = gen.sample(g)
    assert gen.cursor >= len(icons)
    return images,labels,groups
