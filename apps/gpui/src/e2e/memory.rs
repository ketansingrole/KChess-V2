use super::Harness;

fn clock_with_faces_turned(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    app.find("chess-board");
    app.click(("local-mode", 1usize));
    app.click(("clock-rotate", 1usize));
    app.click(("clock-rotate", 2usize));
    app
}

fn press_face_in_turn(app: &mut Harness, n: usize) {
    app.click(("clock-face", 1 + n % 2));
}

fn resident_mib() -> Option<f64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096. / (1024. * 1024.))
}

#[gpui_kit::test]
#[ignore = "a benchmark: prints memory growth; run with --ignored --nocapture"]
fn turned_clock_faces_counting_down(cx: &mut gpui_kit::TestAppContext) {
    let mut app = clock_with_faces_turned(cx);
    for n in 0..20 {
        press_face_in_turn(&mut app, n);
    }
    let Some(base) = resident_mib() else {
        println!("memory turned clock: no /proc on this system");
        return;
    };
    let mut trail = vec![0.];
    let (batches, per_batch) = (4, 50);
    for batch in 0..batches {
        for n in 0..per_batch {
            press_face_in_turn(&mut app, batch * per_batch + n);
        }
        trail.push(resident_mib().unwrap_or(base) - base);
    }
    let presses = (batches * per_batch) as f64;
    let grown = trail.last().copied().unwrap_or_default();
    println!(
        "memory turned clock: {presses} new faces grew the process {grown:.1} MiB \
         ({:.0} KiB per face); after each {per_batch}: {}",
        grown * 1024. / presses,
        trail
            .iter()
            .map(|mib| format!("{mib:.1} MiB"))
            .collect::<Vec<_>>()
            .join(" → ")
    );
}
