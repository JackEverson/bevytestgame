# tools

## `convert_character.py`

Turns Kenney's FBX character pack into a single `.glb` Bevy can load.

Bevy has no FBX support, and Kenney ships the mesh in one file with each
animation in its own — a split glTF has no equivalent of, since one glTF file
carries the mesh, the skeleton and every clip together. This drives Blender
headlessly to merge them.

```bash
"/c/Program Files/Blender Foundation/Blender 5.2/blender.exe" \
  --background --python tools/convert_character.py -- \
  "<pack dir>" "<pack dir>/Skins/zombieMaleA.png" \
  "$(pwd)/assets/models/characters/zombie.glb"
```

What it does, and why each step is needed:

- **Imports the base mesh and rig.**
- **Imports each animation file, steals its action, then deletes the duplicate
  rig it dragged in.** Every clip file contains a whole copy of the skeleton;
  keeping them would export several skeletons and Bevy would bind to the wrong
  one. Actions survive the deletion because `use_fake_user` pins them.
- **Builds the material from a skin PNG.** The pack ships one untextured mesh
  plus interchangeable skin atlases, so there is no material to import. Texture
  interpolation is set to `Closest` to keep the pixel art crisp.
- **Stacks every action as an NLA strip before exporting.** glTF emits one
  animation per strip; without this only the currently-assigned action would
  survive and the rest would silently vanish.

Swapping the skin is just a different PNG argument — `humanMaleA`,
`zombieFemaleA` and so on all fit the same rig.

Clip order in the output is **idle, run, jump**, and `src/animation.rs`
addresses them by index, so changing the list in this script means changing the
constants there too.
