#!/usr/bin/env python3
"""Downloads the original textures and models into target/originals.

Everything is CC0 (public domain): from Poly Haven and ambientCG. Afterwards
`cargo run -p scenery --features tools -- import` shrinks them into assets/.
To add something, put its name in a list below and run both again.
"""
import io
import json
import pathlib
import urllib.request
import zipfile

# Surfaces, used in crates/scenery/src/rooms.rs.
TEXTURES = """floor_tiles_06 worn_tile_floor concrete_floor_damaged_01
blue_plaster_weathered worn_plaster_wall damaged_plaster long_white_tiles
ceiling_interior rusty_metal_sheet old_planks_02 mud_forest rough_linen""".split()
# Props, used in crates/client/src/props.rs.
MODELS = """old_bed_frame wheelchair_01 worn_metal_rack trashbag medical_box
metal_office_desk tool_cart industrial_storage_cart metal_stool_02 wall_clock
vintage_crutches_01 SchoolChair_01 cardboard_box_01 power_box_01
painted_wooden_cabinet hanging_industrial_lamp covered_car
dry_branches_medium_01 fire_alarm caged_hanging_light WetFloorSign_01""".split()
DECALS = "Leaking001 Leaking004 Leaking008".split()

OUT = pathlib.Path(__file__).parent.parent / "target" / "originals"


def get(url):
    request = urllib.request.Request(url, headers={"User-Agent": "asset-fetch/1.0"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def save(path, url):
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(get(url))


def inside(folder, name):
    """Refuses names that would leave `folder`."""
    path = (folder / name).resolve()
    if not path.is_relative_to(folder.resolve()):
        raise ValueError(f"unexpected file name {name}")
    return path


def main():
    for name in TEXTURES:
        files = json.loads(get(f"https://api.polyhaven.com/files/{name}"))
        for ours, theirs in [("diff", "Diffuse"), ("nor", "nor_gl"), ("arm", "arm")]:
            save(OUT / "textures" / f"{name}_{ours}.jpg", files[theirs]["1k"]["jpg"]["url"])
        print("texture", name)
    for name in MODELS:
        files = json.loads(get(f"https://api.polyhaven.com/files/{name}"))
        model = files["gltf"]["1k"]["gltf"]
        folder = OUT / "models" / name
        save(folder / f"{name}.gltf", model["url"])
        for path, part in model["include"].items():
            save(inside(folder, path), part["url"])
        print("model", name)
    for name in DECALS:
        folder = OUT / "decals"
        if not (folder / f"{name}_color.png").exists():
            folder.mkdir(parents=True, exist_ok=True)
            archive = zipfile.ZipFile(io.BytesIO(get(f"https://ambientcg.com/get?file={name}_1K-PNG.zip")))
            for kind in ("Color", "Opacity"):
                data = archive.read(f"{name}_1K-PNG_{kind}.png")
                (folder / f"{name}_{kind.lower()}.png").write_bytes(data)
        print("decal", name)


if __name__ == "__main__":
    main()
