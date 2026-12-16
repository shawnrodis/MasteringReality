use mastering_reality::MasteringReality;
use nih_plug::prelude::*;

fn main() {
    std::env::set_var("MASTERING_REALITY_STANDALONE", "1");
    nih_export_standalone::<MasteringReality>();
}
