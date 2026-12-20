pub fn config(
    scope: &mut v8::PinScope,
    _: v8::FunctionCallbackArguments,
    mut result: v8::ReturnValue,
) {
    let config = serde_json::json!({
        "userAgent": rook_protocol::USER_AGENT,
        "language": rook_protocol::LANGUAGE,
        "platform": std::env::consts::OS,
        // Privacy reduction, not a native CPU/process quota.
        "hardwareConcurrency": std::thread::available_parallelism().map_or(1, |n| n.get().min(2)),
    });
    if let Some(value) = v8::String::new(scope, &config.to_string()) {
        result.set(value.into());
    }
}
