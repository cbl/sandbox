use sandbox::{Listed, base_of, listed};
use serde_json::json;

#[test]
fn accepts_a_base_url_with_or_without_the_version() {
    assert_eq!(base_of("https://api.example.de"), "https://api.example.de");
    assert_eq!(base_of("https://api.example.de/"), "https://api.example.de");
    assert_eq!(
        base_of("https://api.example.de/v1"),
        "https://api.example.de"
    );
    assert_eq!(
        base_of("https://api.example.de/v1/"),
        "https://api.example.de"
    );
}

#[test]
fn reads_models_and_their_context_under_any_of_its_names() {
    let body = json!({ "data": [
        { "id": "a", "context_length": 131_072 },
        { "id": "b", "max_model_len": 65_536 },
        { "id": "c" },
        { "object": "no id" },
    ]});
    let expected = [
        Listed {
            id: "a".to_owned(),
            context: Some(131_072),
        },
        Listed {
            id: "b".to_owned(),
            context: Some(65_536),
        },
        Listed {
            id: "c".to_owned(),
            context: None,
        },
    ];
    assert_eq!(listed(&body), expected);
}

#[test]
fn an_answer_without_data_lists_nothing() {
    assert!(listed(&json!({ "error": "nope" })).is_empty());
}

#[test]
fn sees_a_tool_call_in_either_format() {
    use sandbox::{Format, calls_tool};
    let anthropic = json!({ "content": [
        { "type": "text", "text": "Let me check." },
        { "type": "tool_use", "name": "get_weather", "input": { "city": "Berlin" } },
    ]});
    let openai = json!({ "choices": [{ "message": { "tool_calls": [
        { "type": "function", "function": { "name": "get_weather", "arguments": "{}" } },
    ]}}]});
    assert!(calls_tool(Format::AnthropicBearer, &anthropic));
    assert!(calls_tool(Format::OpenAi, &openai));
    assert!(!calls_tool(Format::AnthropicBearer, &openai));
    assert!(!calls_tool(
        Format::OpenAi,
        &json!({ "choices": [{ "message": { "content": "sunny" } }] })
    ));
}

#[test]
fn speed_counts_the_tokens_after_the_first() {
    let speed = sandbox::Speed {
        first_token: std::time::Duration::from_secs(2),
        generating: std::time::Duration::from_secs(4),
        tokens: 201,
    };
    assert!((speed.per_second() - 50.0).abs() < f64::EPSILON);
}
