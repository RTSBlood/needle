//! Desktop simulator: runs the same user interface on a PC, without a phone.
//!
//! * `needle-sim` opens a window fed by the scripted demo drive.
//! * `needle-sim --screenshot <file.png> [--size <width>x<height>] [--scale <factor>] [--at <seconds>]
//!   [--lang <tag>] [--light] [--settings] [--about] [--limit] [--hud] [--text-scale <factor>]
//!   [--do <action>]...` renders one moment of that drive, or another screen, to a PNG file
//!   without opening a window (`--limit` shows the speed limit, `--hud` the head-up display,
//!   `--text-scale` the larger text a device may ask for; each `--do` acts on the offline data
//!   screens, see `screenshot.rs`).
//!
//! The simulator never uses the network: its offline data comes from a fictional data set.

mod screenshot;

use std::error::Error;
use std::rc::Rc;

use needle::simulator::SimulatedPlatform;
use needle_core::sim::demo_street_source;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.split_first() {
        None => Ok(needle::run(
            Rc::new(SimulatedPlatform::new()),
            Some(Box::new(demo_street_source())),
        )?),
        Some((flag, rest)) if flag == "--screenshot" => {
            screenshot::render(&screenshot::Request::parse(rest)?)
        }
        Some((other, _)) => Err(format!("unknown argument: {other}").into()),
    }
}
