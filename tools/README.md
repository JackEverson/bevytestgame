# tools

## `fbx_to_glb.py`

Converts one Kenney FBX to glTF, since Bevy cannot load FBX.

```bash
B="/c/Program Files/Blender Foundation/Blender 5.2/blender.exe"
K="<path to>/kenney_animated-characters-retro"

# the model, with a skin applied
"$B" --background --python tools/fbx_to_glb.py -- \
  "$K/Model/characterMedium.fbx" \
  "$(pwd)/assets/models/characters/zombie.glb" \
  "$K/Skins/zombieMaleA.png"

# each animation, on its own
"$B" --background --python tools/fbx_to_glb.py -- \
  "$K/Animations/idle.fbx" "$(pwd)/assets/models/characters/idle_animation.glb"
```

## Why one file per clip

A glTF file *can* hold a mesh, a skeleton and every animation together, and
that is what an earlier version of this script tried to build. It produced
clips Bevy reported as playing that deformed nothing: merging means moving
actions between armatures, and Blender 4.4's slotted actions made that fail
silently.

It also isn't necessary. **Bevy identifies an animated bone by a hash of its
name path from the animation root** — so a clip exported from one file binds to
a skeleton exported from another, as long as both came from the same rig. Every
Kenney clip does.

Keeping them separate means each conversion is a straight format change with
nothing clever in it, and each file can be opened and checked on its own.

## Two things to watch

**Bevy only annotates a skeleton if that file has animations.** A model
exported with no clips arrives as ordinary entities — no `AnimationTargetId`,
no `AnimationPlayer` — and every clip silently binds to nothing.
`src/animation.rs` compensates by annotating the rig itself, reproducing the
loader's naming rule. If the rig's root node is ever named something other than
`Root`, update `ANIMATION_ROOT` there to match.

**Check the clip index.** An exported animation file often contains more than
the clip you wanted: `run_animation.glb` holds a static targeting pose at index
0 and the actual run at index 1. Loading index 0 out of habit plays a
motionless pose, which looks exactly like a broken rig. To check a file:

```bash
python -c "
import json,struct
d=open('assets/models/characters/run_animation.glb','rb').read()
n=struct.unpack('<I',d[12:16])[0]
j=json.loads(d[20:20+n])
print([(i,a.get('name')) for i,a in enumerate(j.get('animations',[]))])
print('images:', len(j.get('images',[])))
"
```

`images: 0` means the skin never made it in — the PNG has to be wired into the
material's Base Color as an Image Texture node, not merely present in the file.
