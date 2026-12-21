// Included by the listening tests: runs a stock instrument over timed
// note events (frame, pitch, velocity; 0 = off) and returns the left side.
fn render(kind: &str, events: &[(usize, u8, u8)], len: usize) -> Vec<f32> {
    let mut ins = make_instrument(kind, f64::from(RATE)).expect("a stock instrument");
    let mut out = Vec::with_capacity(len);
    let (mut l, mut r) = ([0f32; 256], [0f32; 256]);
    while out.len() < len {
        let at = out.len();
        let block: Vec<NoteEvent> = events
            .iter()
            .filter(|e| (at..at + 256).contains(&e.0))
            .map(|e| NoteEvent {
                frame: (e.0 - at) as u32,
                pitch: e.1,
                velocity: e.2,
            })
            .collect();
        ins.render(&block, &mut [&mut l, &mut r]);
        out.extend_from_slice(&l);
    }
    out.truncate(len);
    out
}
