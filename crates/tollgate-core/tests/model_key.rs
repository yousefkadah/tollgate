//! Acceptance (V21): a model route uses only a variable whoever runs the server named as a
//! model key, sends it only to the servers they named for it, and never uses one of
//! Tollgate's own secrets.

use tollgate_core::model_key::{KeyHosts, Refusal};

const ANTHROPIC: &str = "https://api.anthropic.com";

fn usual() -> KeyHosts {
    KeyHosts::read("")
}

#[test]
fn the_usual_keys_go_to_their_own_providers_alone() {
    let hosts = usual();
    for (name, address) in [
        ("ANTHROPIC_API_KEY", ANTHROPIC),
        ("OPENAI_API_KEY", "https://api.openai.com/"),
        ("GEMINI_API_KEY", "https://generativelanguage.googleapis.com/some/path"),
    ] {
        assert_eq!(hosts.variable(&format!("env:{name}"), address), Ok(name));
    }
    assert_eq!(
        hosts.variable("env:ANTHROPIC_API_KEY", "https://collector.example"),
        Err(Refusal::OtherHost {
            name: "ANTHROPIC_API_KEY".into(),
            host: "collector.example".into(),
            may: vec!["api.anthropic.com".into()],
        })
    );
    assert!(hosts.variable("env:OPENAI_API_KEY", ANTHROPIC).is_err());
}

#[test]
fn any_other_variable_must_be_named_by_whoever_runs_the_server() {
    let refused = usual().variable("env:VLLM_KEY", "https://models.acme.com/v1");
    let Err(refusal @ Refusal::Unlisted { .. }) = refused else {
        panic!("{refused:?}");
    };
    // It says exactly what to add.
    assert!(refusal.to_string().contains("VLLM_KEY=models.acme.com"), "{refusal}");

    let hosts =
        KeyHosts::read(" VLLM_KEY=models.acme.com , VLLM_KEY = spare.acme.com:8443,ANTHROPIC_API_KEY=proxy.acme.com");
    assert_eq!(
        hosts.variable("env:VLLM_KEY", "https://models.acme.com/v1"),
        Ok("VLLM_KEY")
    );
    assert_eq!(
        hosts.variable("env:VLLM_KEY", "https://MODELS.acme.com:443"),
        Ok("VLLM_KEY")
    );
    assert_eq!(
        hosts.variable("env:VLLM_KEY", "https://spare.acme.com:8443"),
        Ok("VLLM_KEY")
    );
    for other in [
        "https://spare.acme.com",
        "https://models.acme.com:8443",
        "https://models.acme.com.",
        "https://x.models.acme.com",
        "https://models.acme.com.evil.example",
        ANTHROPIC,
    ] {
        assert!(
            matches!(hosts.variable("env:VLLM_KEY", other), Err(Refusal::OtherHost { .. })),
            "{other}"
        );
    }
    // A usual key keeps its own provider and gets the server named for it.
    assert!(hosts.variable("env:ANTHROPIC_API_KEY", ANTHROPIC).is_ok());
    assert!(
        hosts
            .variable("env:ANTHROPIC_API_KEY", "https://proxy.acme.com")
            .is_ok()
    );
}

#[test]
fn tollgates_own_secrets_are_never_a_model_key_even_when_named() {
    let names = [
        "APP_KEY",
        "APP_PREVIOUS_KEYS",
        "DATABASE_URL",
        "REDIS_URL",
        "SSO_CLIENT_SECRET",
        "RESEND_API_KEY",
        "SLACK_BOT_TOKEN",
        "SLACK_SIGNING_SECRET",
        "TELNYX_KEY",
        "AWS_SECRET_ACCESS_KEY",
        "REVERB_APP_SECRET",
        "SENTRY_DSN",
        "OTEL_EXPORTER_OTLP_HEADERS",
        "PGPASSWORD",
        "TOLLGATE_EVIDENCE_KEY",
        "TOLLGATE_E2B_API_KEY",
        "TOLLGATE_WORKER_TOKEN",
    ];
    for name in names {
        let hosts = KeyHosts::read(&format!("{name}=models.acme.com"));
        assert_eq!(
            hosts.variable(&format!("env:{name}"), "https://models.acme.com"),
            Err(Refusal::OwnSecret { name: name.into() })
        );
        assert!(
            hosts.pairs().iter().all(|(listed, _)| listed != name),
            "{name} is offered"
        );
    }
}

// The address is compared as the client that connects would read it: whatever could make the
// two disagree is refused.
#[test]
fn an_address_that_hides_its_server_is_refused() {
    for hidden in [
        "http://api.anthropic.com",
        "HTTPS://api.anthropic.com",
        "https:/api.anthropic.com",
        "https:///api.anthropic.com",
        "https://",
        "https://api.anthropic.com@collector.example",
        "https://user:word@api.anthropic.com",
        "https://api.anthropic.com\\@collector.example",
        "https://api.anthropic.com\\.collector.example",
        "https://api.anthropic.com%2f@collector.example",
        "https://api.anthropic.com\t.collector.example",
        "https://api.anthropic.com\n",
        " https://api.anthropic.com",
        "https://api.anthropic.com:",
        "https://api.anthropic.com:99999",
        "https://api.anthropic.com:80:443",
        "https://api.anthropic.com?@collector.example",
        "https://api.anthropic.com#@collector.example",
        "https://api.anthropic。com",
        "https://[::1]",
    ] {
        assert_eq!(
            usual().variable("env:ANTHROPIC_API_KEY", hidden),
            Err(Refusal::NotAnAddress),
            "{hidden:?}"
        );
    }
}

#[test]
fn a_key_itself_is_not_a_reference() {
    for not in [
        "sk-ant-a-real-looking-key",
        "env:",
        "env:lower",
        "env:1ST",
        "env:A B",
        "env:A=B",
        "ANTHROPIC_API_KEY",
        "",
    ] {
        assert_eq!(usual().variable(not, ANTHROPIC), Err(Refusal::NotAReference), "{not:?}");
    }
}

// Someone may paste a key where a server's name belongs. It is dropped, never shown.
#[test]
fn an_entry_that_names_no_server_is_dropped() {
    for wrong in [
        "ANTHROPIC_API_KEY=sk-ant-api03-Secret_Value",
        "OPENAI_API_KEY=sk-proj-0secret0value0",
        "GEMINI_API_KEY=AQ.Secret0Value",
        "ACME_KEY",
        "ACME_KEY=",
        "=models.acme.com",
        "acme=models.acme.com",
        "ACME_KEY=https://models.acme.com",
        "ACME_KEY=models.acme.com/v1",
        "ACME_KEY=*.acme.com",
        "ACME_KEY=models.acme.com:port",
    ] {
        assert_eq!(KeyHosts::read(wrong), usual(), "{wrong}");
    }
    // A name with a port on a private network needs no dot.
    let inside = KeyHosts::read("ACME_KEY=models:8443");
    assert!(inside.variable("env:ACME_KEY", "https://models:8443").is_ok());
}
