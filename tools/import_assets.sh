#!/bin/sh
# Copies the models and textures this version uses from the C# version: tools/import_assets.sh [path to stride_flow]
# What a model file contains is written in its `projects/blender/ASSET_CONTRACT.md`.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
from="${1:-$here/../../../dot_net/final_flow}"
to="$here/../assets"
mkdir -p "$to/models" "$to/textures/models" "$to/icons"

# A model and its coarser levels, as far as there are any.
models() {
    folder="$1"
    shift
    for name in "$@"; do
        cp "$folder/$name.glb" "$to/models/"
        for level in _lod1 _lod2; do
            if [ -f "$folder/$name$level.glb" ]; then
                cp "$folder/$name$level.glb" "$to/models/"
            fi
        done
    done
}

models "$from/assets/models/units" Hammer Truck Apc Tank Pickup Tel \
    TurretMachineGun TurretGatlingGun TurretGrenadeLauncher TurretRocketLauncher TurretAtMissileLauncher \
    TurretAaMissileLauncher TurretArtillery TurretMainShellGun TurretIcbmLauncher \
    Boat Corvette Destroyer Cruiser Carrier Drone LightSub MediumSub HeavySub \
    NavalTurretAaMissile NavalTurretAntiShipMissile NavalTurretCannon NavalTurretCruiseMissile \
    NavalTurretDepthCharge NavalTurretDroneStrike NavalTurretGatling NavalTurretIcbm NavalTurretLightGun \
    NavalTurretTorpedo \
    QuadDrone TransportHelicopter AttackHelicopter LoiterDrone AttackDrone HeavyPlane AWACS StealthBomber \
    Air_f5a Air_f16a Air_f15c Air_su47 Air_a7 Air_a10 Air_f111f Air_b52h Air_sr71
# The rocket and the satellites are made here, by tools/space_models.py and tools/space_trim.py.
models "$from/Content/Characters" LightArmorHuman UnarmoredHuman MediumArmorHuman HeavyArmorHuman StealthHuman
models "$from/assets/models/buildings" ResearchLab Barracks VehicleFactory Bunker SteelMill Refinery \
    SemiconductorFactory FundraisingCenter HrOffice Storage AirFactory AirFactoryDoorFront AirFactoryDoorBack \
    SpecialFactory Shipyard Runway ParkingSpot Hangar SamSite SentryGun Radar TradeDepot MissileSilo OilRig Sonar \
    Jammer WallSandbag WallConcrete WallBoomBarrierBase WallBoomBarrierArm WallIronGateFrame WallIronGateLeaf \
    SpaceLaunchFacility TrenchRun
models "$from/assets/models/projectiles" AA AGM ATG Cruise DepthCharge GBU ICBM Rocket Shell Torpedo
models "$from/assets/models/civilian" Apartment ApartmentB ApartmentT Rowhouse RowhouseB Tower Rubble
models "$from/assets/models/nature" Spruce0 Spruce1 Pine0 Pine1 Birch0 Birch1 Oak0 Oak1

# The texture sets these models name through their materials.
find "$to/textures/models" -name '*.dds' ! -name 'SpaceTrim_*' -delete
for set in $(grep -aohE '"tex_(cut_)?[A-Za-z0-9_]+"' "$to"/models/*.glb | tr -d '"' | sed -E 's/^tex_(cut_)?//' | sort -u | grep -v '^SpaceTrim$'); do
    cp "$from/assets/textures/models/${set}_c.dds" "$from/assets/textures/models/${set}_n.dds" "$to/textures/models/"
done

cp "$from/assets/graphics/atlas.png" "$to/icons/units.png"
cp "$from/assets/graphics/buildings.png" "$to/icons/buildings.png"
ground="$from/assets/textures/terrain_variants"
cp "$ground/grass/v3_Color.jpg" "$to/textures/grass.jpg"
cp "$ground/rock/v2_Color.jpg" "$to/textures/rock.jpg"
cp "$ground/sand/v0_Color.jpg" "$to/textures/sand.jpg"
