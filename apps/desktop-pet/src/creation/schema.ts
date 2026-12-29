import { z } from 'zod';

// IDs cross scene, selection and saved-revision boundaries. Human labels and
// direction are Unicode. Only references use a portable identifier.
export const key = z.string().regex(/^[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,95}$/);
const authoredId = z.string().min(1);
const label = z.string().trim().min(1).max(120);
const xyz = z.tuple([z.number(), z.number(), z.number()]);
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
  environment: fields.optional(),
  objects: z.array(object),
});
const placeEdit = room
  .partial()
  .required({ id: true })
  .extend({
    remove: z.array(key).optional(),
    environment: fields.nullable().optional(),
  });
const direction = z.string().trim().max(4096);
export const creationSchema = z.strictObject({
  style: direction,
  resident,
  places: z.array(room),
  assets: z.array(pin),
});
export const composeSchema = z.strictObject({
  op: z.literal('compose'),
  style: direction.optional(),
  look: look.nullable().optional(),
  assets: z.array(assetSchema).optional(),
  resident: resident.optional(),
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
