#!/bin/sh
# Copies the models and textures this version uses from the C# version: tools/import_assets.sh [path to stride_flow]
set -e
from="${1:-$(dirname "$0")/../../stride_flow}"
to="$(dirname "$0")/../assets"
mkdir -p "$to/models" "$to/textures"
units="$from/assets/models/units"
for name in Hammer Truck Apc Tank Pickup Tel \
    TurretMachineGun TurretGatlingGun TurretGrenadeLauncher TurretRocketLauncher TurretAtMissileLauncher \
    TurretAaMissileLauncher TurretArtillery TurretMainShellGun TurretIcbmLauncher \
    Boat Corvette Destroyer Cruiser Carrier Drone LightSub MediumSub HeavySub \
    NavalTurretAaMissile NavalTurretAntiShipMissile NavalTurretCannon NavalTurretCruiseMissile \
    NavalTurretDepthCharge NavalTurretDroneStrike NavalTurretGatling NavalTurretIcbm NavalTurretLightGun \
    NavalTurretTorpedo \
    QuadDrone TransportHelicopter AttackHelicopter LoiterDrone AttackDrone HeavyPlane AWACS StealthBomber Jet \
    Air_f5a Air_f16a Air_f15c Air_su47 Air_a7 Air_a10 Air_f111f Air_b52h Air_sr71 \
    Satellite SpaceRocket Icarus OrbitalMissilePlatform; do
    cp "$units/$name.glb" "$to/models/"
done
for name in LightArmorHuman UnarmoredHuman MediumArmorHuman HeavyArmorHuman StealthHuman; do
    cp "$from/Content/Characters/$name.glb" "$to/models/"
done
buildings="$from/assets/models/buildings"
for name in ResearchLab Barracks VehicleFactory Bunker SteelMill Refinery SemiconductorFactory \
    FundraisingCenter HrOffice Storage AirFactory AirFactoryDoorFront AirFactoryDoorBack SpecialFactory Shipyard Runway ParkingSpot Hangar SamSite \
    SentryGun Radar TradeDepot MissileSilo OilRig Sonar Jammer WallSandbag WallConcrete WallBoomBarrierBase \
    WallBoomBarrierArm WallIronGateFrame WallIronGateLeaf SpaceLaunchFacility TrenchRun; do
    cp "$buildings/$name.glb" "$to/models/"
done
for name in AA AGM ATG Cruise DepthCharge GBU ICBM Rocket Shell Torpedo; do
    cp "$from/assets/models/projectiles/$name.glb" "$to/models/"
done
mkdir -p "$to/icons"
cp "$from/assets/graphics/atlas.png" "$to/icons/units.png"
cp "$from/assets/graphics/buildings.png" "$to/icons/buildings.png"
ground="$from/assets/textures/terrain_variants"
cp "$ground/grass/v3_Color.jpg" "$to/textures/grass.jpg"
cp "$ground/rock/v2_Color.jpg" "$to/textures/rock.jpg"
cp "$ground/sand/v0_Color.jpg" "$to/textures/sand.jpg"
