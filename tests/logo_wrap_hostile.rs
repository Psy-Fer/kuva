//! A wrapped sequence logo copied the whole logo's layout for each row,
//! including its category list with one label per position, so wrapping took
//! rows x positions steps. Rendering itself costs far more per position in a
//! debug build than that copy, so a time limit can't tell the two apart; this
//! counts allocations instead. It is the only test in this binary, because
//! the count covers every thread.

mod hostile;

use kuva::plot::logo::{Alphabet, SequenceLogo};
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

fn allocations_for(n: usize) -> usize {
    let logo = SequenceLogo::from_matrix(
        (0..n)
            .map(|p| {
                let mut row = vec![1.0; 4];
                row[p % 4] = 9.0;
                row
            })
            .collect(),
        Alphabet::Dna,
    );
    let (count, scene) = hostile::allocation_count(|| {
        let plots = vec![Plot::SequenceLogo(logo)];
        let layout = Layout::auto_from_plots(&plots);
        render_multiple(plots, layout)
    });
    // Rows of 50 positions, stacked.
    assert!(
        scene.height > (n / 50) as f64 * 100.0,
        "height {}",
        scene.height
    );
    count
}

#[test]
fn wrapping_allocates_in_proportion_to_the_logo_length() {
    let (small, large) = hostile::bounded(64 << 20, || {
        (allocations_for(4_000), allocations_for(16_000))
    });
    // Four times the positions (and rows): about four times the allocations
    // when the work is linear, sixteen times when every row copies every
    // label.
    let ratio = large as f64 / small as f64;
    assert!(ratio < 5.0, "{small} -> {large} allocations (x{ratio:.1})");
}
