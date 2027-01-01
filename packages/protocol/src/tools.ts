/**
 * Zero-dependency LLM Function Calling / JSON Schema tool definitions for embedded & restricted
 * agent environments (mobile apps, browsers, sandboxed runtimes without stdio MCP subprocesses).
 *
 * Compatible with OpenAI Tools, Anthropic Tool Use, Gemini Function Declarations, and Vercel AI SDK.
 */

import { VOXLET_AGENT_STATES } from './control.js';

export interface VoxletJsonSchema {
  type?: string | string[];
  description?: string;
  enum?: Array<string | number | boolean>;
  properties?: Record<string, VoxletJsonSchema>;
  additionalProperties?: boolean | VoxletJsonSchema;
  items?: VoxletJsonSchema;
  required?: string[];
  default?: unknown;
  minimum?: number;
  exclusiveMinimum?: number;
  exclusiveMaximum?: number;
  maximum?: number;
  minItems?: number;
  maxItems?: number;
  uniqueItems?: boolean;
  oneOf?: VoxletJsonSchema[];
}

export interface VoxletAgentToolDefinition {
  name:
    | 'voxlet_author_entity'
    | 'voxlet_craft_pixel'
    | 'voxlet_convert_image'
    | 'voxlet_convert_mesh'
    | 'voxlet_inspect_bundle'
    | 'voxlet_validate_bundle'
    | 'voxlet_send_packet';
  description: string;
  parameters: VoxletJsonSchema;
}

export const VOXLET_PIXEL_GRID_RECIPE_SCHEMA: VoxletJsonSchema = {
  type: 'object',
  description:
    'Zero-image L0 animated pixel sprite recipe. Uses single-character palette keys in ASCII row strings; "." and space are transparent.',
  required: ['id', 'palette', 'frames'],
  properties: {
    id: {
      type: 'string',
      description: 'Short alphanumeric/underscore sprite ID (e.g. "cherry_cat", "coding_bot").',
    },
    world_height_voxels: {
      type: 'number',
      description: 'Rendered world height in voxels (recommended 16-24 for avatars).',
      default: 20,
      minimum: 8,
      maximum: 64,
    },
    fps: {
      type: 'number',
      description: 'Default clip playback frame rate (recommended 4-8 for crisp pixel loops).',
      default: 6,
      minimum: 1,
      maximum: 24,
    },
    mirror_x: {
      type: 'boolean',
      description:
        'When true, each row encodes only the left half of a symmetric character and mirrors horizontally (cuts token cost in half).',
      default: false,
    },
    mirror_center_overlap: {
      type: 'boolean',
      description: 'When true with mirror_x, shares the center column for odd-width sprites.',
      default: false,
    },
    auto_outline: {
      type: 'string',
      description:
        'Optional hex outline color (e.g. "#161b2e") auto-wrapped 1px around opaque silhouette.',
    },
    padding: {
      type: 'number',
      description: 'Transparent border margin in pixels (default 1 prevents edge clipping).',
      default: 1,
      minimum: 0,
      maximum: 8,
    },
    indexed_delta: {
      type: 'boolean',
      description: 'Compact 256-color indexed-delta encoding (default true).',
      default: true,
    },
    palette: {
      type: 'object',
      description: 'Map of single ASCII character -> hex color (#RGB, #RRGGBB, or #RRGGBBAA).',
      additionalProperties: { type: 'string' },
    },
    frames: {
      type: 'array',
      description:
        'Animation frames; each frame is an array of equal-width ASCII rows (recommended 12x12 to 32x32, or half-width with mirror_x:true).',
      minItems: 1,
      items: {
        type: 'array',
        minItems: 1,
        items: { type: 'string' },
      },
    },
    clips: {
      type: 'array',
      description:
        'Named animation clips referencing inclusive 0-based frame ranges (e.g. idle, thinking, speaking, celebrate).',
      items: {
        type: 'object',
        required: ['id', 'start_frame', 'end_frame_incl'],
        properties: {
          id: { type: 'string' },
          start_frame: { type: 'number', minimum: 0 },
          end_frame_incl: { type: 'number', minimum: 0 },
          looped: { type: 'boolean', description: 'Set false to play once and hold the last frame. Defaults to true.' },
          fps: { type: 'number', minimum: 1, maximum: 24 },
        },
      },
    },
  },
};

export const VOXLET_HOST_PACKET_SCHEMA: VoxletJsonSchema = {
  type: 'object',
  description:
    'Live command packet sent to a mounted VoxletView / VoxletStage renderer. Always inspect the bundle first for exact actor_id, clip_id, and socket_id.',
  required: ['cmd'],
  properties: {
    cmd: {
      type: 'string',
      enum: [
        'playActorClip',
        'seekActorTimeMs',
        'seekTimeline',
        'setAgentParam',
        'clearAgentParam',
        'setActorPoseLayer',
        'setActorPoseLayers',
        'setActorJointSprings',
        'setClipMarkers',
        'playActorSequence',
        'spawnActor',
        'despawnActor',
        'setActorTransform',
        'resetActorTransform',
        'setAgentState',
        'setEmotion',
        'setLookAt',
        'setAudioLevel',
        'setSpeechBubble',
        'setSocketPart',
        'clearSocketPart',
        'setActorPalette',
        'setNightBlend',
        'setRenderStyle',
        'setSecondaryMotion',
        'setPixelUpscale',
        'selectPreset',
        'setPaused',
        'setTimeScale',
        'pointerInteract',
        'spawnParticleBurst',
        'setParticleEmitter',
      ],
    },
    actor_id: { type: 'string', description: 'Exact actor_id from bundle summary (e.g. "hero_sprite").' },
    clip_id: { type: 'string', description: 'Exact clip_id from bundle summary (e.g. "idle").' },
    joints: {
      type: 'array',
      description: 'Replace damped joint rotations on one actor. Empty clears. Omit start_ms to trigger now.',
      items: {
        type: 'object',
        additionalProperties: false,
        required: ['bone_id', 'axis', 'rest_deg', 'initial_deg', 'max_deg', 'frequency_hz', 'damping_ratio'],
        properties: {
          bone_id: { type: 'string' },
          axis: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 },
          rest_deg: { type: 'number', minimum: -180, maximum: 180 },
          initial_deg: { type: 'number' },
          max_deg: { type: 'number', exclusiveMinimum: 0, maximum: 180 },
          frequency_hz: { type: 'number', exclusiveMinimum: 0, exclusiveMaximum: 100 },
          damping_ratio: { type: 'number', exclusiveMinimum: 0 },
          velocity_deg_s: { type: 'number' },
          start_ms: { type: 'integer', minimum: 0, maximum: Number.MAX_SAFE_INTEGER },
        },
      },
    },
    layers: {
      type: 'array',
      description: 'Replace all overlays on one actor with disjoint bone subtrees. An empty array clears them.',
      items: {
        type: 'object',
        additionalProperties: false,
        required: ['root_bone_id', 'clip_id', 'weight'],
        properties: {
          root_bone_id: { type: 'string' }, clip_id: { type: 'string' },
          weight: { type: 'number', minimum: 0, maximum: 1 },
          start_ms: {
            type: 'integer', minimum: 0, maximum: Number.MAX_SAFE_INTEGER,
            description: 'Scene time in ms. Omit to keep an existing root and clip running, or start now.',
          },
        },
      },
    },
    layer: {
      type: ['object', 'null'],
      description: 'Host-configured local pose overlay on the specified bone and its descendants. Pass null to clear.',
      additionalProperties: false,
      required: ['root_bone_id', 'clip_id', 'weight'],
      properties: {
        root_bone_id: { type: 'string' }, clip_id: { type: 'string' },
        weight: { type: 'number', minimum: 0, maximum: 1 },
      },
    },
    markers: {
      type: ['array', 'null'],
      description: 'setClipMarkers on one actor and clip. [] observes completion only, null removes the track.',
      items: {
        type: 'object',
        required: ['name', 'time_ms'],
        additionalProperties: false,
        properties: { name: { type: 'string' }, time_ms: { type: 'integer', minimum: 0 } },
      },
    },
    clips: {
      type: 'array',
      description: 'playActorSequence on one actor. Earlier clips run one cycle. Last clip keeps its native mode.',
      minItems: 1,
      items: { type: 'string' },
    },
    priority: { type: 'integer', minimum: 0, maximum: 255, default: 0 },
    template_id: { type: 'string', description: 'Loaded stationary actor to instantiate.' },
    position: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'Stationary actor world position [x,y,z].' },
    yaw: { type: 'number', description: 'Heading in radians.' },
    state: { type: 'string', enum: [...VOXLET_AGENT_STATES] },
    name: { type: 'string', description: 'Host-writable parameter ID from the actor catalog.' },
    time_ms: { type: 'integer', minimum: 0, description: 'Absolute clip time for seekActorTimeMs or scene time for seekTimeline.' },
    group: { type: 'string', description: "For seekTimeline, a sync group or '*' for all stationary actors. Omit for scene clock only." },
    emotion: { type: 'string', description: 'Emotion name (e.g. "happy", "curious", "alert").' },
    intensity: { type: 'number', minimum: 0, maximum: 1 },
    x: { type: 'number', minimum: -1, maximum: 1 },
    y: { type: 'number', minimum: -1, maximum: 1 },
    level: { type: 'number', minimum: 0, maximum: 1 },
    text: { type: 'string' },
    emoji: { type: 'string' },
    duration_ms: { type: 'integer', minimum: 0, description: 'Scene milliseconds. For transforms, zero places immediately.' },
    socket_id: { type: 'string' },
    part_id: { type: ['string', 'null'] },
    remap: {
      type: 'array', maxItems: 4,
      items: { type: 'array', minItems: 2, maxItems: 2, items: { type: 'integer', minimum: 1, maximum: 255 } },
      description: 'Pairs of source and destination solid material indices. [] restores the actor defaults.',
    },
    value: { type: 'number' },
    id: { type: 'string' },
    paused: { type: 'boolean' },
    scale: { type: 'number', description: 'Positive uniform size for setActorTransform, signed playback speed for setTimeScale (reverse requires a stationary cast).' },
    upscale: { type: 'number', minimum: 1, maximum: 8 },
    transparent_bg: { type: 'boolean' },
    parallax_strength: { type: 'number' },
    dof_strength: { type: 'number' },
    sprite_lighting: { type: 'number' },
    enabled: { type: 'boolean' },
    breathing_amp: { type: 'number' },
    sway_amp: { type: 'number' },
    dx: { type: 'number' },
    dy: { type: 'number' },
    impulse: { type: 'boolean' },
    count: { type: 'number', minimum: 1, maximum: 512 },
    rate: { type: 'number', minimum: 0 },
  },
  additionalProperties: true,
};

export const VOXLET_AGENT_TOOLS: readonly VoxletAgentToolDefinition[] = [
  {
    name: 'voxlet_craft_pixel',
    description:
      'Compile an animated pixel grid on device into a playable `.vxc` scene and a transparent `poster.png` thumbnail.',
    parameters: {
      type: 'object',
      required: ['recipe'],
      properties: {
        recipe: VOXLET_PIXEL_GRID_RECIPE_SCHEMA,
        poster_size: {
          type: 'number',
          description: 'Max edge in pixels for the nearest-neighbor transparent poster PNG (default 160).',
          default: 160,
          minimum: 32,
          maximum: 512,
        },
      },
    },
  },
  {
    name: 'voxlet_convert_image',
    description:
      'Convert a local PNG/JPEG/WebP image or multi-frame spritesheet offline into a live `.vxc` bundle and transparent `poster.png`.',
    parameters: {
      type: 'object',
      required: ['input_path'],
      properties: {
        input_path: { type: 'string', description: 'Local file path or file:// URI to source image.' },
        id: { type: 'string', description: 'Output asset ID.' },
        target_height: { type: 'number', default: 96, minimum: 16, maximum: 256 },
        mode: { type: 'string', enum: ['contrast', 'lanczos', 'nearest', 'center'], default: 'contrast' },
        palette_colors: { type: 'number', minimum: 4, maximum: 256 },
        grid: { type: 'string', description: 'Optional spritesheet grid "COLSxROWS" (e.g. "4x2").' },
        auto_slice: { type: 'boolean', description: 'Auto-detect spritesheet cells when true.' },
        clips: { type: 'string', description: 'Optional clip specs like "idle:0-3,celebrate:4-7".' },
        fps: { type: 'number', default: 6, minimum: 1, maximum: 24 },
        poster_size: { type: 'number', default: 160, minimum: 32, maximum: 512 },
      },
    },
  },
  {
    name: 'voxlet_convert_mesh',
    description:
      'Convert a local 3D `.glb`, `.vrm`, or `.obj` mesh offline into a `.vxc` bundle (recommended resolution <= 160 on mobile).',
    parameters: {
      type: 'object',
      required: ['input_path'],
      properties: {
        input_path: { type: 'string', description: 'Local file path or file:// URI to .glb/.vrm/.obj mesh.' },
        id: { type: 'string' },
        resolution: { type: 'number', default: 128, minimum: 32, maximum: 256 },
        representation: { type: 'string', enum: ['surfel', 'sparse_voxel'], default: 'surfel' },
        surfel_outline: { type: 'boolean', default: false },
        retarget_presets: { type: 'boolean', default: true },
        attach_modular_sockets: { type: 'boolean', default: false },
      },
    },
  },
  {
    name: 'voxlet_inspect_bundle',
    description:
      'Inspect a local `.vxc` bundle offline to discover exact `actor_id`, `clip_id`, `socket_id`, and `camera_presets` before sending control packets.',
    parameters: {
      type: 'object',
      required: ['vxc_path'],
      properties: {
        vxc_path: { type: 'string', description: 'Local file path or file:// URI to a `.vxc` bundle.' },
      },
    },
  },
  {
    name: 'voxlet_validate_bundle',
    description: 'Run offline CPU structural and spatial validation on a `.vxc` bundle.',
    parameters: {
      type: 'object',
      required: ['vxc_path'],
      properties: {
        vxc_path: { type: 'string', description: 'Local file path or file:// URI to a `.vxc` bundle.' },
        strict_spatial: { type: 'boolean', default: false },
      },
    },
  },
  {
    name: 'voxlet_author_entity',
    description:
      'Convert RGBA layers, a masked image or a seeded image to editable particles. Build an entity, inspect posed particles with probe_region, trial a split, paint or adjust joints and motion, repair under fixed rules or stage a reusable cast. Check trial.eligible and review required images before publishing.',
    parameters: {
      type: 'object',
      required: ['request'],
      additionalProperties: false,
      properties: {
        output_id: {
          type: 'string',
          description: 'Required for build and scene. Use a fresh 1–64 character name with letters, digits, dashes and internal underscores.',
        },
        request: {
          type: 'object',
          required: ['op'],
          properties: {
            op: { type: 'string', enum: ['build', 'query', 'trial', 'repair', 'scene', 'regions', 'sprite_plan', 'split', 'identity_import', 'shape_math'] },
            task: {
              type: 'object',
              description: 'Use op shape_math and task {kind:"guide"} for geometry examples. Standalone tasks accept multiview, loft, project, warp or coordination with independent 2D sheets. For source-bound observations and proposed edits use op query with request {op:"shape_math", task, revision}.',
            },
            size: { type: 'array', items: { type: 'integer' }, description: 'Width and height for sprite_plan, regions, split or identity_import.' },
            entity_id: { type: 'string', description: 'Required for split and identity_import.' },
            license: { type: 'string' },
            input: {
              type: 'object',
              required: ['kind'],
              description: 'Split and identity_import use same-size row-major RRGGBBAA hex. Supply layers back to front, image and mask, or image and seed [x,y] with optional tolerance. Returns a dots surface for native particle edits.',
              properties: {
                kind: { type: 'string', enum: ['image', 'mask', 'layers', 'segments'] },
                image: { type: 'string' },
                seed: { type: 'array', items: { type: 'integer' } },
                pivot: { type: 'array', items: { type: 'number' } },
                tolerance: { type: 'integer', minimum: 0, maximum: 442 },
                mask: { type: 'string' },
                channel: { type: 'string', enum: ['luma', 'alpha'] },
                layers: { type: 'array', items: { type: 'string' } },
                parts: { type: 'array', minItems: 1, items: {
                  type: 'object', required: ['id', 'role', 'image'],
                  description: 'Named RGBA segment. Optional parent, pivot, mask, channel, fill and tile_size (omit tile_size for identity_import). Back to front.',
                } },
                max_edge: { type: 'integer', minimum: 1, maximum: 65535 },
              },
            },
            regions: {
              type: 'array',
              minItems: 1,
              description: 'Required for identity_import. Nonempty named regions on sampled ink layers returning unconfirmed static REST (__rest, beat 0) identity suggestions.',
              items: {
                type: 'object',
                required: ['part', 'group'],
                additionalProperties: false,
                properties: {
                  part: { type: 'string' },
                  group: { type: 'string' },
                  rect: {
                    type: 'array',
                    minItems: 4,
                    maxItems: 4,
                    items: { type: 'integer', minimum: 0 },
                    description: 'Optional half-open [x, y, width, height] on the sampled canvas; omit for all ink.',
                  },
                },
              },
            },
            rgba_hex: { type: 'string', description: 'Row-major RRGGBBAA pixels for sprite_plan or regions.' },
            options: {
              type: 'object',
              description: 'For sprite_plan omit grid to infer cell boundaries. Optionally pass seed [x,y] in the first cell, include_runs and frame_ms. Review returned region_options before using them. For regions use grid [columns,rows], group alpha or rgba. Supply confirm with source_id, entity_id, rep, ordered parts with role and region numbers per frame, and clip action and edges_ms for animation.',
            },
            source: {
              type: 'object',
              required: ['schema_version', 'entity_id', 'parts', 'representations'],
              properties: {
                schema_version: { type: 'integer', enum: [5] },
                entity_id: { type: 'string' },
                parts: { type: 'object', description: 'Map part keys to role, parent, side, limits_deg and locked fields.' },
                sockets: { type: 'object', description: 'Named sockets with option parts and a default. Actors may inherit, select or remove equipment.' },
                actions: { type: 'object', description: 'Use beats_ms and angles_deg. You can also specify tracks by part and representation_tracks by representation and part. Each angle or trs track has ordered keys from zero to the last beat.' },
                representations: {
                  type: 'object',
                  description: 'Map keys to pixels (canvas, palette, layers with part, offset and frames) or surface (spacing, nodes with patches, shape and material).',
                },
              },
            },
            rep: { type: 'string', description: 'Build just this representation.' },
            request: {
              type: 'object',
              description: 'Query ops include describe, source, neighborhood, action, checks, pixel, pixel_colors (visible part counts per beat in a pixel action), pick, section, coverage, fit, motion, trace, identity, identity_migration, shape_math and probe_region. Use identity for bound source cells and particles, or identity_migration to inspect a proposed change. For multiple linked controls use shape_math with task {kind:"coordination",input} and the current revision. For probe_region match the preview rep, action, time_ms, size [w,h] and optional view_deg [yaw,pitch], revision and detail (default full). Use top-left pixels for region {kind:"point",at:[x,y]}, {kind:"rect",rect:[x,y,w,h]} or {kind:"mask",rect,rows} with binary rows. Filter by part and patch. Set details to true for IDs and samples.',
            },
            policy: { type: 'object', description: 'Fixed rules, required views and visual_review for checks, trial and repair.' },
            add_goals: { type: 'object', description: 'Extend the trial policy with required goals from the proposed action. Existing constraints stay in force.' },
            changes: {
              type: 'array',
              items: { type: 'object' },
              description: 'Trial batches with rep and ops targeting named parts. On a single surface use split with part, patch and one of selection, exact ids or seed with optional radius and tolerance. Optional new_part and parent-local pivot. Reuse a confirmed probe_region group.selection at its revision in split or draw with stroke.region {kind:"selection",selection}. Use set_joint on a rigid subtree to edit parent, axis, limits_deg or pivot (coordinates or pivot_point {part,patch,point_id}). Review trial.joint_impacts. Use animate for new tracks and angle for existing beats. For independent keys use insert_key/update_key with part, action and key {ms,deg}, or local:true with key {ms,translation,rotation_quat,scale} on a surface. Use remove_key with ms. This creates an editable candidate.',
            },
            budget: { type: 'integer', minimum: 0, maximum: 65535 },
            sources: { type: 'object', description: 'For scene, map cast directory keys to entity documents.' },
            cast: { type: 'object', description: 'Scene id, assets, actors with optional equipment, sync_group and phase_ms, named sites with actor, uses, optional marker and occupied_by, camera presets, environment and acceptance checks. Optional environment.staging sets a screen or panorama backdrop, lighting and particle surface reveal tracks. environment.interactions binds cross-actor follows and contact-driven actions or scalar parameters.' },
            perform: { type: 'object', description: 'Apply an action once to a selection by id or leftmost.' },
            inspection: { type: 'object', description: 'Scene views, times_ms, viewport, markers, site_filter with near, purpose and available_only, named probes and expected results in expect. A probe with kind probe_region takes region, optional subject {actor,part?,patch?} and details. Inspect missed and ambiguous pixels before choosing a group.' },
          },
        },
      },
    },
  },
  {
    name: 'voxlet_send_packet',
    description:
      'Send a live HostPacket command to the currently mounted Voxlet renderer (e.g. play clip, change emotion/agent state, toggle night lighting, spawn particles).',
    parameters: {
      type: 'object',
      required: ['packet'],
      properties: {
        packet: VOXLET_HOST_PACKET_SCHEMA,
      },
    },
  },
];

/**
 * Concise system-prompt snippet for mobile/embedded AI Agents authoring live Voxlet avatars
 * without shell, CLI, or desktop MCP access.
 */
export const VOXLET_MOBILE_AVATAR_SYSTEM_PROMPT = [
  'You can author and control live animated Voxlet avatars completely offline on device:',
  '1. For crisp pixel avatars/mascots (zero external image gen), call `voxlet_craft_pixel` with a 12x12 to 24x24 grid (use `mirror_x: true` for symmetric faces to halve tokens, set `auto_outline: "#161b2e"`, `padding: 1`, and define clips such as `idle`, `thinking`, `speaking`, `celebrate`).',
  '2. For user photos or generated artwork/spritesheets, call `voxlet_convert_image` (pass `grid` + `clips` for animated sheets).',
  '3. The pixel and image tools can output both a live `.vxc` bundle and a transparent `poster.png` thumbnail (use `poster.png` for list cells and Reduce Motion fallback; mount `<VoxletView>` only for active detail/mirror views).',
  '4. Always read `summary.actors[0].id` and `summary.actors[0].clips` from the tool response (or call `voxlet_inspect_bundle`) before calling `voxlet_send_packet` — never guess `actor_id` or `clip_id`.',
  '5. For a reusable entity, call voxlet_author_entity with an editable source and query its real parts and actions. Build exports contain scenes, packs and editable maps. A trial leaves the original intact.',
].join('\n');
/** Native MCP authoring session. Offer this tool only on hosts with a mounted
 * composed scene directory and a native project repository. */
export interface VoxletWorldPreviewEdit {
  actors?: Record<string, {
    asset: string;
    position?: [number, number, number];
    yaw_deg?: number;
    scale?: number;
    action?: string;
    phase_ms?: number;
    sync_group?: string | null;
    equipment?: Record<string, string | null>;
  }>;
  remove_actors?: string[];
  /** A single stroke or a nonempty list applied in order across resident assets. */
  paint?: VoxletWorldPaint | VoxletWorldPaint[];
}

export interface VoxletWorldPaint {
  asset: string;
  part: string;
  patch: string;
  id: string;
  point_ids: string[];
  material: { rgb: [number, number, number]; metallic?: number; roughness?: number; emissive?: number };
}

export type VoxletWorldEditRequest =
  | { op: 'status' }
  | { op: 'prepare'; generation: number; edit: VoxletWorldPreviewEdit }
  | { op: 'apply' | 'cancel'; job_id: number }
  | { op: 'undo'; generation: number }
  | { op: 'stage'; generation: number; library: string; scene: string; operation_id?: string };

const worldUnit: VoxletJsonSchema = { type: 'number', minimum: 0, maximum: 1 };
const worldStroke: VoxletJsonSchema = {
  type: 'object', required: ['asset', 'part', 'patch', 'id', 'point_ids', 'material'], additionalProperties: false,
  properties: {
    asset: { type: 'string' }, part: { type: 'string' }, patch: { type: 'string' }, id: { type: 'string' },
    point_ids: { type: 'array', minItems: 1, uniqueItems: true, items: { type: 'string' } },
    material: {
      type: 'object', required: ['rgb'], additionalProperties: false,
      properties: {
        rgb: { type: 'array', minItems: 3, maxItems: 3, items: { type: 'integer', minimum: 0, maximum: 255 } },
        metallic: worldUnit, roughness: worldUnit, emissive: worldUnit,
      },
    },
  },
};
export const VOXLET_WORLD_EDIT_TOOL = {
  name: 'voxlet_world_edit',
  description: 'Native MCP only. Prepare a local change on a mounted scene, poll status, then apply or cancel its job. Undo removes the last preview step. Explicit stage creates a guarded trial, requiring operation_id for paint. Acceptance remains separate.',
  parameters: {
    type: 'object',
    required: ['op'],
    additionalProperties: false,
    properties: {
      op: { type: 'string', enum: ['status', 'prepare', 'apply', 'cancel', 'undo', 'stage'] },
      generation: { type: 'integer', minimum: 0, description: 'Required for prepare, undo and stage. Read from load or status.' },
      job_id: { type: 'integer', minimum: 1, description: 'Required for apply or cancel.' },
      edit: {
        type: 'object',
        description: 'An atomic preview of complete actor upserts, removals and ordered paint strokes on resident assets.',
        additionalProperties: false,
        properties: {
          actors: { type: 'object', additionalProperties: {
            type: 'object', required: ['asset'],
            properties: {
              asset: { type: 'string' }, position: { type: 'array', minItems: 3, maxItems: 3, items: { type: 'number' } },
              yaw_deg: { type: 'number' }, scale: { type: 'number' }, action: { type: 'string' },
              phase_ms: { type: 'integer', minimum: 0 }, sync_group: { type: ['string', 'null'] }, equipment: { type: 'object' },
            },
          } },
          remove_actors: { type: 'array', uniqueItems: true, items: { type: 'string' } },
          paint: {
            description: 'One stroke or a nonempty array. Use distinct IDs per asset. Later strokes replace earlier materials.',
            oneOf: [worldStroke, { type: 'array', minItems: 1, items: worldStroke }],
          },
        },
      },
      library: { type: 'string' },
      scene: { type: 'string', description: 'Mounted scene directory relative to library.' },
      operation_id: { type: 'string' },
    },
  },
} satisfies { name: 'voxlet_world_edit'; description: string; parameters: VoxletJsonSchema };
