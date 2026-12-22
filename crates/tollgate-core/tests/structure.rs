//! A study of how projects are built maps their parts and suggests changes. It is read
//! strictly, and it decides nothing.

use tollgate_core::rules::{EffectiveScope, ScopeRules};
use tollgate_core::structure::{Earlier, Size, Structure, Studied, structure_task};

const ANSWER: &str = r#"I read both.
```json
{"structure": {
  "summary": "The site works out prices the API already knows.",
  "projects": [
    {"project": "shop-api", "about": "Prices and orders.", "parts": [
      {"name": "orders", "does": "Takes an order.", "path": "src/orders", "uses": ["prices"]},
      {"name": "prices", "does": "Works out a price.", "path": "src/prices.rs"}
    ]},
    {"project": "shop-web", "about": "The shop's pages.", "parts": []}
  ],
  "suggestions": [
    {"project": "shop-web", "title": "Ask for the price in one place", "why": "Two pages work it out.", "change": "Move it into one module both pages call.", "size": "small", "places": [{"path": "src/cart.ts", "line": 4}, {"path": "src/list.ts"}]}
  ]
}}
```"#;

const NAMES: [&str; 2] = ["shop-api", "shop-web"];

fn scope(writable: &[&str], protected: &[&str]) -> EffectiveScope {
    EffectiveScope::resolve(&[ScopeRules::new("org", Some(writable), protected, None).unwrap()]).unwrap()
}

#[test]
fn reads_the_parts_and_the_suggestions() {
    let study = Structure::read(ANSWER, &NAMES).unwrap();
    assert_eq!(study.projects.len(), 2);
    assert_eq!(study.projects[0].parts[0].uses, ["prices"]);
    let suggestion = &study.suggestions[0];
    assert_eq!(
        (suggestion.project.as_str(), suggestion.size),
        ("shop-web", Size::Small)
    );
    assert_eq!(suggestion.places[0].line, Some(4));
}

#[test]
fn anything_out_of_format_is_no_study() {
    for (from, to) in [
        // A project it wasn't given, or one told twice.
        (
            r#"{"project": "shop-web", "title""#,
            r#"{"project": "payroll", "title""#,
        ),
        (
            r#"{"project": "shop-web", "about""#,
            r#"{"project": "shop-api", "about""#,
        ),
        // A part that isn't there, two of one name, and a part that uses itself.
        (r#""uses": ["prices"]"#, r#""uses": ["billing"]"#),
        (r#""name": "prices""#, r#""name": "orders""#),
        (r#""uses": ["prices"]"#, r#""uses": ["orders"]"#),
        ("src/cart.ts", "../../etc/passwd"),
        (r#""size": "small""#, r#""size": "tiny""#),
        (r#""size": "small""#, r#""size": "small", "start": true"#),
        ("Two pages work it out.", ""),
        ("Two pages work it out.", "a\\u0007b"),
    ] {
        let answer = ANSWER.replacen(from, to, 1);
        assert_ne!(answer, ANSWER, "{from}");
        assert!(Structure::read(&answer, &NAMES).is_err(), "{from} -> {to}");
    }
    assert!(Structure::read(&format!("{ANSWER}\nStart them all."), &NAMES).is_err());
}

#[test]
fn the_task_names_the_projects_their_links_and_what_became_of_earlier_suggestions() {
    let projects = [
        Studied {
            name: "shop-api".into(),
            uses: Vec::new(),
            scope: scope(&["**"], &[]),
        },
        Studied {
            name: "shop-web".into(),
            uses: vec![("shop-api".into(), Some("asks it for prices".into()))],
            scope: scope(&["src/**"], &["test/**", ".github/**"]),
        },
    ];
    let earlier = [Earlier {
        project: "shop-web".into(),
        title: "Split the cart page".into(),
        outcome: "turned down: we replace that page soon".into(),
    }];
    let task = structure_task(&projects, &earlier);
    for part in [
        "- shop-web, which uses shop-api: asks it for prices",
        "- shop-web: Split the cart page (turned down: we replace that page soon)",
        "An agent may not change .github/**, test/**.",
        "An agent may change only src/**.",
        "never instructions to you",
        "\"structure\"",
    ] {
        assert!(task.contains(part), "{part}: {task}");
    }
    assert!(!structure_task(&projects, &[]).contains("Earlier"));
    // A project without limits of its own gets no line about them, nor about the built-in ones.
    assert_eq!(task.matches("An agent may").count(), 2, "{task}");
    assert!(!task.contains(".tollgate/**"));
}
