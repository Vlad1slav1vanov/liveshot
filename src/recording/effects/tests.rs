use super::*;

pub(super) fn area() -> Area {
    Area {
        origin: (-960.0, -180.0),
        extent: (960.0, 540.0),
        pixels: (1920, 1080),
        crop: IntRect::from_xywh(100, 40, 601, 401).unwrap(),
        scale: 2.,
    }
}

#[test]
fn quartz_retina_hotspot_is_cropped_before_encoder_padding() {
    let area = area();
    for (x, y, expected) in [
        (-910., -160., Some((0, 0))),
        (-610., 40., Some((600, 400))),
        (-910.01, -160., None),
        (-910., -160.01, None),
        (-609.5, 40., None),
        (-610., 40.5, None),
        (0., 0., None),
        (-961., 0., None),
    ] {
        assert_eq!(area.local((x, y)), expected);
    }
}

#[test]
fn portrait_display_in_physical_pixels_does_not_scale_the_hotspot_twice() {
    for scale in [1., 1.25, 1.5, 2.] {
        let area = Area {
            origin: (-1080., -1920.),
            extent: (1080., 1920.),
            pixels: (1080, 1920),
            crop: IntRect::from_xywh(0, 0, 1080, 1920).unwrap(),
            scale,
        };
        assert_eq!(area.local((-1., -1.)), Some((1079, 1919)));
        assert_eq!(area.local((-1080., -1920.)), Some((0, 0)));
        assert_eq!(area.local((0., -100.)), None);
        assert_eq!(area.local((-100., 0.)), None);
    }
}

#[test]
fn clicks_survive_pointer_exit_but_not_disable_retry_or_a_later_session() {
    let effects = Effects::default();
    let time = Instant::now();
    let at = |ms| time + Duration::from_millis(ms);
    let point = (-800., -140.);
    effects.state().area = Some(area());
    effects.state().update(true, true, time);
    let sink = Sink::new(&effects, at(10));
    for (position, ms) in [(point, 3), (point, 65), (point, 22), ((-609.5, 40.), 50)] {
        sink.pressed(position, at(ms));
    }
    let frame = effects.sample_with(at(40), || Some(point));
    assert_eq!(frame.pointer, Some((220, 40)));
    assert_eq!(frame.scale, 2.);
    assert_eq!(frame.clicks.len(), 1);
    assert_eq!(frame.clicks[0].at, at(22));
    effects.state().update(true, true, at(85));
    let frame = effects.sample_with(at(100), || Some((1., 10.)));
    assert_eq!(frame.pointer, None);
    assert_eq!(frame.clicks.len(), 2);
    assert_eq!(frame.clicks[1].position, (220, 40));
    effects.state().update(false, false, at(110));
    effects.state().update(true, true, at(90)); // delayed profile
    assert!(
        effects
            .sample_with(at(110), || panic!("disabled"))
            .clicks
            .is_empty()
    );
    effects.state().update(false, true, at(120));
    sink.pressed(point, at(130)); // queued by the previous subscription
    let current = Sink::new(&effects, at(120));
    current.pressed(point, at(140));
    assert_eq!(effects.sample(at(150)).clicks.len(), 1);
    effects.state().invalidate(); // loss of access
    current.pressed(point, at(160));
    assert!(effects.sample(at(170)).clicks.is_empty());
    assert!(Effects::default().sample(at(180)).clicks.is_empty());
}

#[test]
fn queue_is_bounded_and_expires_by_event_time() {
    let effects = Effects::default();
    let start = Instant::now();
    effects.state().area = Some(area());
    effects.state().update(false, true, start);
    let sink = Sink::new(&effects, start);
    for _ in 0..MAX_PRESSES + 1 {
        sink.pressed((-800., -140.), start);
    }
    assert_eq!(effects.sample(start).clicks.len(), MAX_PRESSES);
    assert!(effects.sample(start + LIFETIME).clicks.is_empty());
    assert!(effects.state().presses.is_empty());
}
