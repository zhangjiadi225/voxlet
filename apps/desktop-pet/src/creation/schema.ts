import { z } from 'zod';
import { actions, type Action } from '../art/visitor/actions.ts';

// IDs cross scene, selection and saved-revision boundaries. Human labels and
// direction are Unicode. Only references use a portable identifier.
export const key = z.string().regex(/^[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,95}$/);
const authoredId = z.string().min(1);
const label = z.string().trim().min(1).max(120);
const xyz = z.tuple([z.number(), z.number(), z.number()]);
const cue = z.enum(Object.keys(actions) as [Action, ...Action[]]);
// Times and distances are declarative inputs shared by the local editor, MCP
// and imported designs. Only action IDs can select animation in the player.
const gait = z.strictObject({
  clip: authoredId.optional(),
  leftClip: authoredId.optional(),
  stride: z.float32().positive().optional(),
  cycleMs: z.int().positive().optional(),
  startMs: z.int().nonnegative().optional(),
  syncFootsteps: z.boolean().optional(),
});
const locomotion = z.strictObject({
  walk: gait.optional(),
  run: gait.optional(),
  runAt: z.number().nonnegative().optional(),
  flyAt: z.number().nonnegative().optional(),
  jumpAt: z.union([z.literal(false), z.number().positive()]).optional(),
  flight: z
    .strictObject({
      enabled: z.boolean().optional(),
      clip: authoredId.optional(),
      height: z.float32().nonnegative().optional(),
      durationMs: z.int().positive().optional(),
    })
    .optional(),
  speed: z.number().positive().optional(),
  transitionMs: z.int().min(40).max(2500).optional(),
});
const behavior = z.strictObject({
  excursions: z.boolean().optional(),
  rules: z
    .array(
      z.strictObject({
        action: cue,
        period: z.enum(['night', 'morning', 'afternoon', 'evening']).optional(),
        minEnergy: z.number().min(0).max(100).optional(),
        maxEnergy: z.number().min(0).max(100).optional(),
        enabled: z.boolean().optional(),
        bias: z.number().min(-40).max(40).optional(),
        cooldownMs: z.int().nonnegative().optional(),
      })
    )
    .optional(),
});
const framing = z.strictObject({
  follow: z.boolean().optional(),
  smallWidth: z.number().positive().optional(),
  smallHeight: z.float32().min(16).optional(),
  sleepHeight: z.float32().min(16).optional(),
  flightHeight: z.float32().min(16).optional(),
  blendMs: z.int().nonnegative().optional(),
  quality: z.enum(['native', 'auto', 'high']).optional(),
});
const fields = z.record(z.string(), z.unknown());
const source = z.looseObject({
  schema_version: z.literal(5),
  entity_id: authoredId,
  parts: fields,
  actions: fields.optional(),
  representations: z.record(z.string(), z.looseObject({ kind: z.enum(['surface', 'pixels']) })),
});
// The actual grammar for the entity body belongs to the v5 scene compiler.
// Program text is kept as inert provenance for the next author, never executed.
export const assetSchema = z.strictObject({
  id: key,
  rep: authoredId,
  source,
  program: z.string().optional(),
});
const pin = z.strictObject({ id: key, revision: z.int().positive() });
export const savedAsset = assetSchema.extend({ revision: pin.shape.revision });
const pose = {
  asset: key,
  name: label,
  action: authoredId.optional(),
  scale: z.number().positive().optional(),
  yaw_deg: z.number().optional(),
  equipment: z.record(authoredId, authoredId.nullable()).optional(),
};
const tint = z.string().regex(/^#[0-9a-fA-F]{6}$/);
const look = z.strictObject({ coat: tint.optional(), braids: tint.optional(), wings: tint.optional() });
const resident = z.strictObject({
  ...pose,
  asset: z.union([key, z.literal('@starbridge')]),
  look: look.optional(),
  clips: z.record(key, authoredId).optional(),
});
const object = z.strictObject({
  ...pose,
  id: key,
  position: xyz,
  phase_ms: z.int().nonnegative().optional(),
  sync_group: key.optional(),
  use: z
    .strictObject({
      label,
      position: xyz.optional(),
      yaw_deg: z.number().optional(),
      residentAction: authoredId.optional(),
      objectAction: authoredId.optional(),
      approach: z.tuple([z.float32(), z.float32(), z.float32()]).optional(),
      sequence: z.array(authoredId).min(1).optional(),
      objectSequence: z.array(authoredId).min(1).optional(),
      camera: key.optional(),
      activity: z.union([cue, z.literal(false)]).optional(),
      holdMs: z.int().positive().max(2147483647).optional(),
    })
    .optional(),
  destination: key.optional(),
});
const camera = z.strictObject({
  id: key,
  name: label,
  target: xyz,
  yaw_rad: z.number(),
  pitch_rad: z.number(),
  ortho_height_voxels: z.number().min(16),
});
const room = z.strictObject({
  id: key,
  name: label,
  spawn: xyz.optional(),
  door: xyz.optional(),
  cameras: z.array(camera).optional(),
  framing: framing.optional(),
  environment: fields.optional(),
  objects: z.array(object),
});
const placeEdit = room
  .partial()
  .required({ id: true })
  .extend({
    remove: z.array(key).optional(),
    environment: fields.nullable().optional(),
    framing: framing.nullable().optional(),
  });
const direction = z.string().trim().max(4096);
export const creationSchema = z.strictObject({
  style: direction,
  resident,
  locomotion: locomotion.optional(),
  behavior: behavior.optional(),
  places: z.array(room),
  assets: z.array(pin),
});
export const composeSchema = z.strictObject({
  op: z.literal('compose'),
  style: direction.optional(),
  look: look.nullable().optional(),
  assets: z.array(assetSchema).optional(),
  resident: resident.optional(),
  locomotion: locomotion.nullable().optional(),
  behavior: behavior.nullable().optional(),
  place: placeEdit.optional(),
  related: z.array(placeEdit).optional(),
});
export type Compose = z.infer<typeof composeSchema>;
export type Creation = z.infer<typeof creationSchema>;
export type Location = Creation['places'][number];
export type Actor = Location['objects'][number];
export type Asset = z.infer<typeof assetSchema>;
export type SavedAsset = z.infer<typeof savedAsset>;
export type Position = z.infer<typeof xyz>;
export const maxDocumentBytes = 16 * 1024 * 1024;
