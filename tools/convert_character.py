"""Merge Kenney's FBX character and its separate animation clips into one .glb.

Run headless:
    blender --background --python convert_character.py -- <pack_dir> <skin.png> <out.glb>

Kenney ships the mesh in one FBX and each animation in its own file, all sharing
an identical rig. glTF has no such split - a single file carries the mesh, the
skeleton and every clip - so the job is to import the base, import each animation
file, steal its action, and bin the duplicate rig it dragged in with it.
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


def import_fbx(path):
    """Imports and returns the objects that arrived, so they can be told apart
    from everything already in the scene."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.fbx(filepath=path, automatic_bone_orientation=True)
    return [o for o in bpy.data.objects if o not in before]


def find_armature(objects):
    for obj in objects:
        if obj.type == "ARMATURE":
            return obj
    return None


def main():
    args = argv_after_ddash()
    pack_dir, skin_path, out_path = args[0], args[1], args[2]

    clear_scene()

    # --- base mesh + rig -----------------------------------------------------
    base_objects = import_fbx(os.path.join(pack_dir, "Model", "characterMedium.fbx"))
    base_rig = find_armature(base_objects)
    if base_rig is None:
        raise SystemExit("no armature in the base model")

    meshes = [o for o in base_objects if o.type == "MESH"]
    print(f"[convert] base rig '{base_rig.name}', {len(meshes)} mesh object(s)")

    # The base file may itself carry a bind/rest action. Anything already
    # present is not one of the clips we care about.
    pre_existing = set(bpy.data.actions)

    # --- animation clips -----------------------------------------------------
    # Each clip file brings a whole duplicate rig. The action is what we want;
    # the rig gets deleted immediately so the export contains exactly one
    # skeleton. Actions survive deletion because `use_fake_user` pins them.
    clips = []
    for name in ("idle", "run", "jump"):
        clip_path = os.path.join(pack_dir, "Animations", f"{name}.fbx")
        if not os.path.exists(clip_path):
            print(f"[convert] SKIP missing {clip_path}")
            continue

        imported = import_fbx(clip_path)
        clip_rig = find_armature(imported)
        action = None
        if clip_rig and clip_rig.animation_data and clip_rig.animation_data.action:
            action = clip_rig.animation_data.action
        else:
            fresh = [a for a in bpy.data.actions if a not in pre_existing
                     and a not in [c[1] for c in clips]]
            action = fresh[0] if fresh else None

        if action is None:
            print(f"[convert] WARNING no action found in {name}.fbx")
        else:
            action.name = name
            action.use_fake_user = True
            clips.append((name, action))
            print(f"[convert] clip '{name}' -> action '{action.name}'")

        # Bin the duplicate rig and its meshes.
        bpy.ops.object.select_all(action="DESELECT")
        for obj in imported:
            obj.select_set(True)
        bpy.ops.object.delete()

    # --- skin ----------------------------------------------------------------
    # The pack ships one untextured mesh plus interchangeable skin atlases, so
    # the material has to be built here rather than coming through the FBX.
    if os.path.exists(skin_path):
        image = bpy.data.images.load(skin_path)
        material = bpy.data.materials.new("character_skin")
        material.use_nodes = True
        bsdf = material.node_tree.nodes["Principled BSDF"]
        tex = material.node_tree.nodes.new("ShaderNodeTexImage")
        tex.image = image
        # Pixel art: keep the texels crisp rather than smearing them.
        tex.interpolation = "Closest"
        material.node_tree.links.new(bsdf.inputs["Base Color"], tex.outputs["Color"])
        bsdf.inputs["Roughness"].default_value = 0.9
        bsdf.inputs["Metallic"].default_value = 0.0

        for mesh in meshes:
            mesh.data.materials.clear()
            mesh.data.materials.append(material)
        print(f"[convert] applied skin {os.path.basename(skin_path)}")
    else:
        print(f"[convert] WARNING skin not found: {skin_path}")

    # --- stash every clip on the rig so the exporter emits them all ----------
    # glTF exports one animation per NLA strip. Without this only the action
    # currently assigned would survive, and the other two would silently vanish.
    if base_rig.animation_data is None:
        base_rig.animation_data_create()
    base_rig.animation_data.action = None

    for name, action in clips:
        track = base_rig.animation_data.nla_tracks.new()
        track.name = name
        strip = track.strips.new(name, int(action.frame_range[0]), action)
        strip.name = name

    bpy.ops.object.select_all(action="SELECT")

    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_animations=True,
        export_animation_mode="NLA_TRACKS",
        export_apply=False,
        export_yup=True,
    )

    print(f"[convert] wrote {out_path}")
    print(f"[convert] clips exported: {[n for n, _ in clips]}")


main()
