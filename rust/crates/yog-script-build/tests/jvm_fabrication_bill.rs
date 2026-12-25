//! The same authored billing model and provider compile and execute on JVM
//! as well as native Rust, independently of the game's host services.
mod support;

#[test]
fn authored_billing_model_and_legacy_provider_match_reference_on_jvm() {
    let Some(result) = support::run(
        &[
            (
                "FabricationBill.ys",
                include_str!("fixtures/native_fabrication/FabricationBill.ys"),
            ),
            (
                "FabricationQuote.ys",
                include_str!("fixtures/native_fabrication/FabricationQuote.ys"),
            ),
        ],
        include_str!("fixtures/native_fabrication/jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
