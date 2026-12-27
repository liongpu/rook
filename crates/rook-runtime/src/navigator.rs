pub fn config(
    scope: &mut v8::PinScope,
    _: v8::FunctionCallbackArguments,
    mut result: v8::ReturnValue,
) {
    let (user_agent, language) = scope
        .get_slot::<crate::dom::HostSlot>()
        .map(|slot| {
            let host = slot.borrow();
            (
                host.user_agent_override
                    .clone()
                    .unwrap_or_else(|| rook_protocol::USER_AGENT.into()),
                host.language_override
                    .clone()
                    .unwrap_or_else(|| rook_protocol::LANGUAGE.into()),
            )
        })
        .unwrap_or_else(|| {
            (
                rook_protocol::USER_AGENT.into(),
                rook_protocol::LANGUAGE.into(),
            )
        });
    let config = serde_json::json!({
        "userAgent": user_agent,
        "language": language,
        "platform": std::env::consts::OS,
        // Privacy reduction, not a native CPU/process quota.
        "hardwareConcurrency": std::thread::available_parallelism().map_or(1, |n| n.get().min(2)),
    });
    if let Some(value) = v8::String::new(scope, &config.to_string()) {
        result.set(value.into());
    }
}
