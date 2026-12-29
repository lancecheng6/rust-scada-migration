use rust_scada::domain::PlcData;

#[derive(serde::Deserialize)]
struct Fixture {
    input_hex: String,
    expected: Expected,
}

#[derive(serde::Deserialize)]
struct Expected {
    feed_pump_state: bool,
    add_pump_state: bool,
    air_pump_state: bool,
    circle_pump_state: bool,
    out_valve_state: bool,
    system_state: bool,
    pressure_in: f32,
    pressure_out: f32,
    temp_in: f32,
    temp_out: f32,
    pressure_boiler: f32,
    level_boiler: f32,
    temp_boiler: f32,
    level_tank: f32,
}

#[test]
fn rust_decode_equals_csharp_dataconvertlib_golden() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("fixtures/plc_decode_golden.json")).unwrap();
    let bytes = decode_hex(&fixture.input_hex);
    let actual = PlcData::decode_db1(&bytes).unwrap();
    let expected = fixture.expected;

    assert_eq!(actual.feed_pump_state, expected.feed_pump_state);
    assert_eq!(actual.add_pump_state, expected.add_pump_state);
    assert_eq!(actual.air_pump_state, expected.air_pump_state);
    assert_eq!(actual.circle_pump_state, expected.circle_pump_state);
    assert_eq!(actual.out_valve_state, expected.out_valve_state);
    assert_eq!(actual.system_state, expected.system_state);
    assert_eq!(actual.pressure_in.to_bits(), expected.pressure_in.to_bits());
    assert_eq!(
        actual.pressure_out.to_bits(),
        expected.pressure_out.to_bits()
    );
    assert_eq!(actual.temp_in.to_bits(), expected.temp_in.to_bits());
    assert_eq!(actual.temp_out.to_bits(), expected.temp_out.to_bits());
    assert_eq!(
        actual.pressure_boiler.to_bits(),
        expected.pressure_boiler.to_bits()
    );
    assert_eq!(
        actual.level_boiler.to_bits(),
        expected.level_boiler.to_bits()
    );
    assert_eq!(actual.temp_boiler.to_bits(), expected.temp_boiler.to_bits());
    assert_eq!(actual.level_tank.to_bits(), expected.level_tank.to_bits());
}

fn decode_hex(value: &str) -> Vec<u8> {
    assert_eq!(value.len() % 2, 0);
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(text, 16).unwrap()
        })
        .collect()
}
