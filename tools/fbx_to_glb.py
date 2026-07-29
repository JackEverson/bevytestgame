"""Convert a single Kenney FBX to glTF, optionally applying a skin texture.

    blender --background --python tools/fbx_to_glb.py -- <in.fbx> <out.glb> [skin.png]

One file in, one file out. Deliberately no merging.

An earlier version of this script imported the mesh and every animation and
merged them into one .glb, because that is what a glTF file "should" look like.
It produced clips that Bevy reported as playing and which deformed nothing:
moving an action between armatures is fragile, and Blender 4.4's slotted actions
made it fragile in a way that fails silently.

It is not needed. Bevy identifies an animated bone by a hash of its name path
from the animation root, so a clip exported from one file binds perfectly well
to a skeleton exported from another - provided both came from the same rig,
which every Kenney clip does. Keeping the files separate means every conversion
is a straight format change with nothing clever in it, and each one can be
opened and checked on its own.

The one thing the engine will not do for you: Bevy's glTF loader only tags a
skeleton with animation components if *that file* contains animations. A model
exported with no clips arrives as plain entities. `src/animation.rs` handles
that by annotating the rig itself.
"""

import bpy
import os
import sys


def argv_after_ddash():
    return sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []


def clear_scene():
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete()
    for block in (bpy.data.meshes, bpy.data.armatures, bpy.data.actions,
                  bpy.data.materials, bpy.data.images):
        for item in list(block):
            block.remove(item)


def apply_skin(skin_path):
    """Builds a material from a skin atlas.

    The pack ships one untextured mesh plus interchangeable skins, so there is
    no material in the FBX to import - it has to be created here or the model
    exports flat-coloured.
    """
    image = bpy.data.images.load(skin_path)
    material = bpy.data.materials.new("skin")
    material.use_nodes = True
    bsdf = material.node_tree.nodes["Principled BSDF"]
    tex = material.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = image
    # Pixel art: keep the texels crisp instead of smearing them.
    tex.interpolation = "Closest"
    material.node_tree.links.new(bsdf.inputs["Base Color"], tex.outputs["Color"])
    bsdf.inputs["Roughness"].default_value = 0.9
    bsdf.inputs["Metallic"].default_value = 0.0

    for obj in bpy.data.objects:
        if obj.type == "MESH":
            obj.data.materials.clear()
            obj.data.materials.append(material)


def main():
    args = argv_after_ddash()
    if len(args) < 2:
        raise SystemExit("usage: -- <in.fbx> <out.glb> [skin.png]")

    source, out_path = args[0], args[1]
    skin_path = args[2] if len(args) > 2 else None

    clear_scene()
    bpy.ops.import_scene.fbx(filepath=source, automatic_bone_orientation=True)

    if skin_path:
        if os.path.exists(skin_path):
            apply_skin(skin_path)
            print(f"[convert] skin: {os.path.basename(skin_path)}")
        else:
            print(f"[convert] WARNING skin not found: {skin_path}")

    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_animations=True,
        export_yup=True,
    )

    actions = [a.name for a in bpy.data.actions]
    print(f"[convert] wrote {out_path}")
    print(f"[convert] actions present: {actions}")


main()
