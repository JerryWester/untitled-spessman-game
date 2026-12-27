use spessman_matter::{Mixture, Substance};

use super::*;

/// The air around every body in the test.
#[derive(Resource)]
struct Room {
    air: Mixture,
    volume: f64,
}

struct Lab(App);

impl Lab {
    fn new(air: Mixture, volume: f64) -> Self {
        let mut app = App::new();
        app.insert_resource(Room { air, volume });
        let breathe = |mut room: ResMut<Room>, mut bodies: Query<&mut Airway>| {
            let volume = room.volume;
            for mut airway in &mut bodies {
                airway.breathe(Some((&mut room.air, volume)), BODY_STEP);
            }
        };
        app.add_systems(Update, (breathe, run_bodies()).chain());
        Self(app)
    }

    fn body(&mut self, organs: impl IntoIterator<Item = OrganKind>) -> Entity {
        let world = self.0.world_mut();
        let body = world.spawn(BodyPools::human()).id();
        for kind in organs {
            let organ = kind.spawn(Organ { condition: 1.0 }, &mut world.commands());
            world.commands().entity(organ).insert(ImplantedIn(body));
        }
        world.flush();
        body
    }

    fn human(&mut self) -> Entity {
        self.body(human_organs().map(|(kind, _)| kind))
    }

    fn organ(&mut self, body: Entity, name: &str) -> Entity {
        let kind = OrganKind::named(name).unwrap();
        let mut organs = self
            .0
            .world_mut()
            .query::<(Entity, &OrganKind, &ImplantedIn)>();
        organs
            .iter(self.0.world())
            .find(|(_, k, host)| **k == kind && host.0 == body)
            .unwrap()
            .0
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / BODY_STEP) as usize {
            self.0.update();
        }
    }

    fn condition(&self, body: Entity) -> Condition {
        *self.0.world().get(body).unwrap()
    }

    /// Runs until something is true of the body, and says how long that took.
    fn seconds_until(&mut self, body: Entity, done: impl Fn(Condition) -> bool) -> f64 {
        let mut seconds = 0.0;
        while !done(self.condition(body)) {
            self.run(BODY_STEP);
            seconds += BODY_STEP;
            assert!(seconds < 10_000.0, "{:?}", self.condition(body));
        }
        seconds
    }

    fn total_moles(&mut self) -> f64 {
        let world = self.0.world_mut();
        let mut bodies = world.query::<(&Airway, &Blood)>();
        let inside: f64 = bodies
            .iter(world)
            .map(|(airway, blood)| airway.0.total_moles() + blood.0.total_moles())
            .sum();
        inside + world.resource::<Room>().air.total_moles()
    }
}

fn fresh(volume: f64) -> Lab {
    Lab::new(Mixture::fresh_air(volume), volume)
}

#[test]
fn a_human_in_good_air_stays_well() {
    let mut lab = fresh(1e6);
    let human = lab.human();
    lab.run(3600.0);
    let condition = lab.condition(human);
    assert_eq!(condition.awareness, 1.0, "{condition:?}");
    assert!((condition.blood_oxygen - 0.93).abs() < 0.02);
    let brain = lab.organ(human, "human brain");
    assert_eq!(lab.0.world().get::<Organ>(brain).unwrap().condition, 1.0);
}

#[test]
fn a_vacuum_knocks_you_out_and_then_kills_you() {
    let mut lab = Lab::new(Mixture::default(), 1e6);
    let human = lab.human();
    let out = lab.seconds_until(human, |c| !c.awake);
    assert!((12.0..30.0).contains(&out), "out after {out} s");
    let dead = out + lab.seconds_until(human, |c| !c.alive);
    assert!((50.0..120.0).contains(&dead), "dead after {dead} s");
}

#[test]
fn fresh_air_brings_you_round() {
    let mut lab = Lab::new(Mixture::default(), 1e6);
    let human = lab.human();
    lab.seconds_until(human, |c| !c.awake);
    lab.0.insert_resource(Room {
        air: Mixture::fresh_air(1e6),
        volume: 1e6,
    });
    let woke = lab.seconds_until(human, |c| c.awake);
    assert!(woke < 30.0, "woke after {woke} s");
    lab.run(600.0);
    assert_eq!(lab.condition(human).awareness, 1.0);
}

#[test]
fn five_people_use_up_a_small_cabin() {
    let mut lab = fresh(22.0);
    let crew: Vec<Entity> = (0..5).map(|_| lab.human()).collect();
    let before = lab.total_moles();
    lab.run(120.0);
    assert_eq!(lab.condition(crew[0]).awareness, 1.0);
    let minutes = 2.0 + lab.seconds_until(crew[0], |c| !c.awake) / 60.0;
    assert!((5.0..40.0).contains(&minutes), "{minutes} minutes");
    // Oxygen became carbon dioxide, and nothing appeared or vanished.
    assert!((lab.total_moles() / before - 1.0).abs() < 1e-9);
    let room = lab.0.world().resource::<Room>();
    assert!(
        room.air
            .partial_pressure(Substance::carbon_dioxide(), room.volume)
            > 5.0
    );
}

#[test]
fn an_organ_works_at_once_in_another_body() {
    let mut lab = fresh(1e6);
    let donor = lab.human();
    let patient = lab.body(["human heart", "human brain"].map(|n| OrganKind::named(n).unwrap()));
    lab.seconds_until(patient, |c| !c.awake);
    let lungs = lab.organ(donor, "human lungs");
    lab.0
        .world_mut()
        .entity_mut(lungs)
        .insert(ImplantedIn(patient));
    lab.seconds_until(patient, |c| c.awake);
    lab.seconds_until(donor, |c| !c.awake);
}

#[test]
fn organs_run_in_things_that_are_not_bodies_and_outlive_them() {
    let mut lab = fresh(1e6);
    let human = lab.human();
    let lungs = lab.organ(human, "human lungs");
    let shelf = lab.0.world_mut().spawn_empty().id();
    lab.0
        .world_mut()
        .entity_mut(lungs)
        .insert(ImplantedIn(shelf));
    lab.run(5.0);
    lab.0.world_mut().despawn(shelf);
    lab.run(5.0);
    assert!(lab.0.world().get::<Organ>(lungs).unwrap().condition > 0.0);
}

/// Any organs, any number of them, in any air: nothing crashes, and no quantity
/// is ever negative, infinite or out of balance.
#[test]
fn random_bodies_never_make_impossible_values() {
    let mut state = 7u32;
    let mut random = move |below: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) % below
    };
    let kinds: Vec<OrganKind> = OrganKind::all().collect();
    for _ in 0..60 {
        let volume = f64::from(random(40) + 1);
        let contents: Vec<_> = Substance::all()
            .map(|s| (s, f64::from(random(3)) * f64::from(random(2000))))
            .collect();
        let mut lab = Lab::new(
            Mixture::new(contents, 100.0 + f64::from(random(500))),
            volume,
        );
        let bodies: Vec<Entity> = (0..3)
            .map(|_| {
                let organs: Vec<_> = (0..random(9))
                    .map(|_| kinds[random(kinds.len() as u32) as usize])
                    .collect();
                lab.body(organs)
            })
            .collect();
        let before = lab.total_moles();
        for _ in 0..200 {
            lab.run(BODY_STEP);
            assert!((lab.total_moles() / before - 1.0).abs() < 1e-9);
            for &body in &bodies {
                let world = lab.0.world();
                let blood = world.get::<Blood>(body).unwrap();
                let airway = world.get::<Airway>(body).unwrap();
                for mixture in [&blood.0, &airway.0] {
                    assert!(mixture.temperature().is_finite());
                    assert!(Substance::all().all(|s| mixture.moles(s) >= 0.0));
                }
                let condition = lab.condition(body);
                assert!((0.0..=1.0).contains(&condition.awareness));
                assert!((0.0..=1.0).contains(&condition.blood_oxygen));
            }
        }
    }
}
