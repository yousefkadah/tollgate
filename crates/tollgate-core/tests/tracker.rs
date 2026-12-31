//! Acceptance: in a tracker that an organization built itself, Tollgate calls only tools that say
//! they only read, that are about tasks, and that need nothing it would have to guess.

use tollgate_core::tracker::{Call, Input, List, Tool, lists, place};

/// A tool with its inputs: `action=list|read` takes fixed values, and `id!` is required.
fn tool<'a>(name: &'a str, inputs: &[&'a str]) -> Tool<'a> {
    let input = |written: &'a str| {
        let (name, choices) = written.split_once('=').unwrap_or((written, ""));
        Input {
            name: name.trim_end_matches('!'),
            required: name.ends_with('!'),
            choices: choices.split('|').filter(|choice| !choice.is_empty()).collect(),
        }
    };
    Tool {
        name,
        only_reads: true,
        inputs: inputs.iter().copied().map(input).collect(),
    }
}

fn changing<'a>(tool: Tool<'a>) -> Tool<'a> {
    Tool {
        only_reads: false,
        ..tool
    }
}

fn names(tools: &[Tool]) -> Vec<String> {
    lists(tools).into_iter().map(|list| list.name).collect()
}

#[test]
fn one_tool_can_list_the_tasks_and_read_one() {
    let tickets = tool(
        "read-desk-tickets",
        &["action!=list|read", "ticket_id", "ticket_status=new|done", "limit"],
    );
    assert_eq!(
        lists(&[tickets]),
        [List {
            name: "desk-tickets".to_string(),
            all: Call {
                tool: "read-desk-tickets",
                action: Some(("action", "list")),
            },
            at_most: Some("limit"),
            page: None,
            since: None,
            status: Some(("ticket_status", vec!["new", "done"])),
            one: Call {
                tool: "read-desk-tickets",
                action: Some(("action", "read")),
            },
            id: "ticket_id",
        }]
    );
}

#[test]
fn two_tools_can_share_that() {
    for (all, one, id) in [
        ("list_issues", "get_issue", "issue_id"),
        ("listIssues", "getIssue", "issueId"),
        ("issues.list", "issues.read", "id"),
        ("search-issues-tool", "show-issue-tool", "key"),
        ("get_issues", "get_issue_by_id", "issue_number"),
    ] {
        let required = format!("{id}!");
        let tools = [tool(all, &["per_page", "state"]), tool(one, &[&required])];
        let found = lists(&tools);
        assert_eq!(found.len(), 1, "{all}");
        let list = &found[0];
        assert_eq!(list.name, "issues");
        assert_eq!((list.all.tool, list.one.tool, list.id), (all, one, id));
        assert_eq!((list.all.action, list.one.action), (None, None));
        assert_eq!(list.at_most, Some("per_page"));
        // It takes any text there, so nothing says which there are.
        assert_eq!(list.status, None);
    }
}

#[test]
fn a_tool_that_doesnt_say_it_only_reads_is_never_called() {
    let both = || tool("desk-tickets", &["action!=list|read|assign", "ticket_id"]);
    assert_eq!(names(&[both()]), ["desk-tickets"]);
    assert!(names(&[changing(both())]).is_empty());
    let (all, one) = (|| tool("list_tasks", &[]), || tool("get_task", &["id!"]));
    assert_eq!(names(&[all(), one()]), ["tasks"]);
    assert!(names(&[changing(all()), one()]).is_empty());
    assert!(names(&[all(), changing(one())]).is_empty());
}

#[test]
fn only_what_is_about_tasks_counts() {
    let reads = |name| tool(name, &["action!=list|read", "id"]);
    let tools = [
        reads("read-tickets"),
        reads("read-clients"),
        reads("read-invoices"),
        // About something that belongs to a ticket.
        reads("read-ticket-comments"),
        reads("list_task_templates"),
        // Only sounds like it.
        reads("read-multitasks"),
        reads("read-bugs"),
        reads("read-stories"),
        reads("read-todos"),
    ];
    assert_eq!(names(&tools), ["tickets", "bugs", "stories", "todos"]);
}

#[test]
fn what_would_have_to_be_guessed_is_left_out() {
    for unusable in [
        // Which project?
        tool("read-tasks", &["action!=list|read", "project_id!", "task_id"]),
        // It can't list them, or can't read one.
        tool("read-tasks", &["action!=search|read", "task_id"]),
        tool("read-tasks", &["action!=list|count", "task_id"]),
        // Nothing says which one to read.
        tool("read-tasks", &["action!=list|read", "limit"]),
        // The action could be anything.
        tool("read-tasks", &["action!", "task_id"]),
    ] {
        assert!(lists(std::slice::from_ref(&unusable)).is_empty(), "{unusable:?}");
    }
    let one = || tool("get_task", &["task_id!"]);
    assert!(lists(&[tool("search_tasks", &["query!"]), one()]).is_empty());
    assert!(lists(&[tool("list_tasks", &[]), tool("get_task", &["task_id!", "board!"])]).is_empty());
    assert!(lists(&[one()]).is_empty());
    assert!(lists(&[tool("list_tasks", &[])]).is_empty());
}

#[test]
fn a_list_goes_with_the_tool_that_reads_the_same() {
    let tools = [
        tool("list_client_tasks", &[]),
        tool("list_tasks", &[]),
        tool("get_task", &["id!"]),
        tool("get_client_task", &["client_task_id", "id!"]),
        // Said already.
        tool("read-tasks", &["action!=list|read", "id"]),
    ];
    let found = lists(&tools);
    let pairs: Vec<_> = found.iter().map(|list| (list.all.tool, list.one.tool)).collect();
    assert_eq!(
        pairs,
        [("list_client_tasks", "get_client_task"), ("list_tasks", "get_task")]
    );
}

/// What an API can do is named by its description, or by the kind of request and its address.
#[test]
fn an_api_lists_its_tasks_in_the_same_way() {
    let listing = || {
        tool(
            "listTasks",
            &["page", "per_page", "created_since", "changed_since", "status=new|done"],
        )
    };
    let operations = [
        listing(),
        changing(tool("createTask", &[])),
        // What is gone since then: a list of its own, which nobody asked for.
        tool("listDeletedTasks", &["since!", "page", "per_page"]),
        tool("getTask", &["id!"]),
        changing(tool("updateTask", &["id!"])),
        tool("listClients", &["page"]),
        tool("getClient", &["id!"]),
    ];
    let found = lists(&operations);
    assert_eq!(found.len(), 1);
    let list = &found[0];
    assert_eq!(
        (list.name.as_str(), list.all.tool, list.one.tool),
        ("tasks", "listTasks", "getTask")
    );
    assert_eq!(list.at_most, Some("per_page"));
    assert_eq!(list.page, Some("page"));
    assert_eq!(list.since, Some("changed_since"));

    // When a task was made says nothing about what is new on it, and a bare `since` doesn't say
    // what it means.
    let others = tool("listTasks", &["created_since", "since", "page_token"]);
    let found = lists(&[others, tool("getTask", &["id!"])]);
    assert_eq!((found[0].page, found[0].since), (None, None));
}

#[test]
fn a_task_is_read_at_its_own_place_and_no_other() {
    let tasks = "https://crm.example.com/api/tasks/{id}";
    for id in ["12", "CRM-12", "0b1c.2", "a_b~c:d"] {
        assert_eq!(
            place(tasks, "id", id),
            Some(format!("https://crm.example.com/api/tasks/{id}"))
        );
    }
    for elsewhere in [
        "",
        ".",
        "..",
        "...",
        "12/notes",
        "../clients",
        "%2e%2e",
        "12?all=1",
        "12#",
        "1 2",
        "{id}",
        "é",
    ] {
        assert_eq!(place(tasks, "id", elsewhere), None, "{elsewhere}");
    }
    // It takes something else too, or not this.
    assert_eq!(place("https://crm.example.com/{board}/tasks/{id}", "id", "12"), None);
    assert_eq!(place("https://crm.example.com/tasks", "id", "12"), None);
    assert_eq!(place(tasks, "task_id", "12"), None);
}
