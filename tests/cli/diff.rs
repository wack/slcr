//! `slcr diff OLD NEW`.
//!
//! What the diff holds is the library's to test; these tests pin what the
//! command reports and writes.

use super::{
    TODO_API_JSON, TODO_API_MD, TODO_API_TOML, TODO_API_YAML, Workspace, with_violation,
    with_warning,
};

/// The canon example revised for the worked example of the diff's design.
const PROPOSED_YAML: &str = include_str!("../fixtures/todo-api.proposed.spec.yaml");
/// The worked example's diff, as the library writes it.
const DIFF_JSON: &str = include_str!("../fixtures/todo-api.diff.json");

/// A small specification, the base of a revision that holds every kind of
/// edit a pair of specifications can have.
const SHOP: &str = r#"$schema: https://slcr.dev/reference/schemas/spec/v1.schema.json
formatVersion: "1"
spec:
  name: shop
root:
  kind: section
  id: SEC-001
  title: Shop
  children:
    - kind: section
      id: SEC-002
      title: Orders
      body: How orders are placed.
      children:
        - kind: requirement
          id: REQ-001
          title: Orders are accepted
          body: The shop MUST accept orders.
          rationale: Orders are the business.
          modality: MUST
          refinement: AND
          children:
            - kind: requirement
              id: REQ-002
              title: Orders are priced
              body: The shop MUST price each order.
              modality: MUST
              refines: [REQ-001]
            - kind: requirement
              id: REQ-003
              title: Orders are confirmed
              body: The shop MUST confirm each order.
              modality: MUST
              refines: [REQ-001]
              acceptanceCriteria:
                - kind: acceptanceCriterion
                  id: AC-001
                  title: A confirmation is sent
                  body: Placing an order sends a confirmation.
            - kind: requirement
              id: REQ-004
              title: Orders are logged
              body: The shop SHOULD log each order.
              modality: SHOULD
              refines: [REQ-001]
    - kind: section
      id: SEC-003
      title: Payments
      children:
        - kind: requirement
          id: REQ-005
          title: Cards are charged
          body: The shop MUST charge cards.
          modality: MUST
          dependsOn: [REQ-002]
glossary:
  kind: section
  id: SEC-004
  title: Glossary
  terms:
    - kind: term
      id: TERM-001
      title: Order
      aliases: [Purchase]
      definition: A customer's request to buy items.
"#;

/// [SHOP] revised: renamed; REQ-001 retitled, without its rationale, and
/// its refiners reordered; REQ-002 weakened to SHOULD; REQ-004 removed;
/// REQ-005 moved under Orders, depending on REQ-003 instead of REQ-002;
/// Payments given a body and a new requirement, REQ-006, with a rationale
/// of two paragraphs and a term; and the term given another alias.
const SHOP_REVISED: &str = r#"$schema: https://slcr.dev/reference/schemas/spec/v1.schema.json
formatVersion: "1"
spec:
  name: store
root:
  kind: section
  id: SEC-001
  title: Shop
  children:
    - kind: section
      id: SEC-002
      title: Orders
      body: How orders are placed.
      children:
        - kind: requirement
          id: REQ-001
          title: Orders are taken
          body: The shop MUST accept orders.
          modality: MUST
          refinement: AND
          children:
            - kind: requirement
              id: REQ-003
              title: Orders are confirmed
              body: The shop MUST confirm each order.
              modality: MUST
              refines: [REQ-001]
              acceptanceCriteria:
                - kind: acceptanceCriterion
                  id: AC-001
                  title: A confirmation is sent
                  body: Placing an order sends a confirmation.
            - kind: requirement
              id: REQ-002
              title: Orders are priced
              body: The shop SHOULD price each order.
              modality: SHOULD
              refines: [REQ-001]
        - kind: requirement
          id: REQ-005
          title: Cards are charged
          body: The shop MUST charge cards.
          modality: MUST
          dependsOn: [REQ-003]
    - kind: section
      id: SEC-003
      title: Payments
      body: How customers pay.
      children:
        - kind: requirement
          id: REQ-006
          title: Refunds are issued
          body: The shop MUST refund a cancelled order.
          rationale: |-
            Customers expect their money back.

            Card networks require it.
          modality: MUST
          usesTerm: [TERM-001]
glossary:
  kind: section
  id: SEC-004
  title: Glossary
  terms:
    - kind: term
      id: TERM-001
      title: Order
      aliases: [Purchase, Basket]
      definition: A customer's request to buy items.
"#;

/// The canon example in YAML, with every content field of REQ-003
/// rewritten: what reusing its ID for another requirement looks like.
fn with_reused_id() -> String {
    TODO_API_YAML
        .replace("title: GET reads an item", "title: Lists are archived")
        .replace(
            "The endpoint MUST accept GET to read an item.",
            "A list MUST be archived after a year.",
        )
}

/// A workspace holding the worked example: the canon example and its
/// revision.
fn worked_example() -> Workspace {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.yaml", TODO_API_YAML)
        .file("todo-api.proposed.yaml", PROPOSED_YAML);
    workspace
}

#[test]
fn diff_help() {
    assert_cmd_snapshot!(Workspace::new().slcr(&["diff", "--help"]));
}

#[test]
fn diff_reports_no_difference() {
    let workspace = Workspace::new();
    workspace
        .file("old.yaml", TODO_API_YAML)
        .file("new.yaml", TODO_API_YAML);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "old.yaml", "new.yaml"]));
}

#[test]
fn diff_reports_the_worked_example() {
    let workspace = worked_example();
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml", "todo-api.proposed.yaml"]));
    // A diff is written to stdout only.
    assert_eq!(
        workspace.files(),
        ["todo-api.proposed.yaml", "todo-api.yaml"]
    );
}

#[test]
fn diff_reports_each_kind_of_edit() {
    let workspace = Workspace::new();
    workspace
        .file("shop.yaml", SHOP)
        .file("shop.revised.yaml", SHOP_REVISED);
    assert_cmd_snapshot!(
        "forward",
        workspace.slcr(&["diff", "shop.yaml", "shop.revised.yaml"])
    );
    // The other way, each edit is its inverse.
    assert_cmd_snapshot!(
        "backward",
        workspace.slcr(&["diff", "shop.revised.yaml", "shop.yaml"])
    );
}

#[test]
fn diff_reads_each_file_in_its_own_format() {
    let workspace = worked_example();
    workspace
        .file("todo-api.toml", TODO_API_TOML)
        .file("todo-api.json", TODO_API_JSON);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.toml", "todo-api.yaml"]));

    // The base in any format diffs to the same edits.
    let expected = workspace
        .slcr(&["diff", "todo-api.yaml", "todo-api.proposed.yaml"])
        .output()
        .unwrap();
    for base in ["todo-api.toml", "todo-api.json"] {
        let output = workspace
            .slcr(&["diff", base, "todo-api.proposed.yaml"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{base}");
        assert_eq!(output.stdout, expected.stdout, "{base}");
        assert!(output.stderr.is_empty(), "{base}");
    }
}

#[test]
fn diff_warns_about_a_suspected_id_reuse() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.yaml", TODO_API_YAML)
        .file("todo-api.reused.yaml", with_reused_id());
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml", "todo-api.reused.yaml"]));
}

#[test]
fn diff_reports_warnings_and_diffs_anyway() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.yaml", TODO_API_YAML)
        .file("todo-api.warned.yaml", with_warning());
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml", "todo-api.warned.yaml"]));
}

#[test]
fn diff_refuses_an_old_file_that_breaks_its_invariants() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.broken.yaml", with_violation())
        .file("todo-api.yaml", TODO_API_YAML);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.broken.yaml", "todo-api.yaml"]));
}

#[test]
fn diff_refuses_a_new_file_that_breaks_its_invariants() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.yaml", TODO_API_YAML)
        .file("todo-api.broken.yaml", with_violation());
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml", "todo-api.broken.yaml"]));
}

#[test]
fn diff_reports_both_files_that_break_their_invariants() {
    let workspace = Workspace::new();
    workspace
        .file("old.yaml", with_violation())
        .file("new.yaml", with_violation());
    assert_cmd_snapshot!(workspace.slcr(&["diff", "old.yaml", "new.yaml"]));
}

#[test]
fn diff_writes_the_worked_example_as_json() {
    let workspace = worked_example();
    let output = workspace
        .slcr(&[
            "diff",
            "--format",
            "json",
            "todo-api.yaml",
            "todo-api.proposed.yaml",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), DIFF_JSON);
}

#[test]
fn diff_writes_no_difference_as_json() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.toml", TODO_API_TOML)
        .file("todo-api.yaml", TODO_API_YAML);
    let args = ["diff", "--format", "json", "todo-api.toml", "todo-api.yaml"];
    assert_cmd_snapshot!(workspace.slcr(&args));
}

#[test]
fn diff_writes_warnings_in_json() {
    let workspace = Workspace::new();
    workspace
        .file("todo-api.yaml", TODO_API_YAML)
        .file("todo-api.reused.yaml", with_reused_id());
    let args = [
        "diff",
        "--format",
        "json",
        "todo-api.yaml",
        "todo-api.reused.yaml",
    ];
    assert_cmd_snapshot!(workspace.slcr(&args));
}

#[test]
fn diff_requires_two_files() {
    let workspace = Workspace::new();
    workspace.file("todo-api.yaml", TODO_API_YAML);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml"]));
}

#[test]
fn diff_takes_only_two_files() {
    let args = ["diff", "a.yaml", "b.yaml", "c.yaml"];
    assert_cmd_snapshot!(Workspace::new().slcr(&args));
}

#[test]
fn diff_reports_a_missing_file() {
    let workspace = Workspace::new();
    workspace.file("todo-api.yaml", TODO_API_YAML);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "todo-api.yaml", "missing.yaml"]));
}

#[test]
fn diff_rejects_an_unsupported_format() {
    let workspace = Workspace::new();
    workspace
        .file("SPEC.md", TODO_API_MD)
        .file("todo-api.yaml", TODO_API_YAML);
    assert_cmd_snapshot!(workspace.slcr(&["diff", "SPEC.md", "todo-api.yaml"]));
}

#[test]
fn diff_rejects_an_unknown_output_format() {
    let workspace = worked_example();
    let args = [
        "diff",
        "--format",
        "xml",
        "todo-api.yaml",
        "todo-api.proposed.yaml",
    ];
    assert_cmd_snapshot!(workspace.slcr(&args));
}
