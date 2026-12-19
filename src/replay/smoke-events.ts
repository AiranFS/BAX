import { heading, sampleTrack, type Flight, type ReplayScene } from "./scene";
import type { SmokeCue } from "./smoke-layer";
import { UnitType } from "./unit-kinds";

// BA-Units Ammunitions: indirect-fire smoke durations since 1.5. Older scenes use 60 s.
const shellSeconds = new Map<number, number>([
  ...[132, 136].map(id => [id, 30] as const),
  ...[73, 87, 192, 193, 414, 420].map(id => [id, 40] as const),
  ...[68, 149, 152, 237, 349, 606, 612].map(id => [id, 60] as const),
]);
export const isSmokeShell = (id: number) => shellSeconds.has(id);
export type SmokeActivation = SmokeCue & { unit: number };

/** Built once on map load. Share the projectile renderer's exact flight for ground impacts. */
export function smokeEvents(scene: ReplayScene, flight: (shotIndex: number) => Flight | null): SmokeActivation[] {
  const cues: SmokeActivation[] = [];
  const [major, minor] = (scene.client ?? "").split(".").map(Number);
  const shorterSmoke = major > 1 || (major === 1 && minor >= 5);
  scene.shots.forEach((shot, index) => {
    const seconds = shellSeconds.get(shot.ammo);
    if (seconds === undefined) return;
    const r = shot.ammo === 73 ? 30 : 50; // The Grad rocket makes a smaller screen.
    const f = flight(index);
    if (f) cues.push({ source: "shell", unit: shot.shooter, x: f.to.x, z: f.to.z, r, start: shot.t + f.duration, duration: shorterSmoke ? seconds : 60, fade: 3 });
  });
  const p = { x: 0, y: 0, z: 0 };
  for (const [start, id] of scene.vehicleSmoke) {
    const u = scene.byId.get(id);
    if (!u || u.type !== UnitType.Vehicle || !sampleTrack(u.track, start, p)) continue;
    // The activation has no emitter transform. Use the model's displayed heading
    // when there is a measured direction of travel; otherwise centre it on the hull.
    const yaw = heading(u.track, start, NaN), offset = 7;
    const x = p.x + (Number.isFinite(yaw) ? Math.sin(yaw) * offset : 0);
    const z = p.z + (Number.isFinite(yaw) ? Math.cos(yaw) * offset : 0);
    // Vehicle ability ammo 268. The brief exit transition is for replay readability.
    cues.push({ source: "vehicle", unit: id, x, z, r: 35, start, duration: 30, fade: 2.3 });
  }
  return cues;
}
