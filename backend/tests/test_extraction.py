from app.services.extraction import extract_rules, extract_update, from_bolna

NAMES = ["Rahul Mehta", "Priya Nair", "Arjun Rao"]


def test_rahul_blocked_on_priya_becomes_dependency():
    t = "user: I couldn't complete the authentication API. I'm waiting for the frontend API requirements from Priya."
    ext = extract_rules(t, "Rahul Mehta", NAMES)
    assert ext.previous_commitment_status == "not_completed"
    assert ext.blockers and "Priya" in ext.blockers[0]
    assert ext.dependencies == ["Priya Nair - frontend API requirements"]  # canonical full name


def test_mention_without_blocking_context_is_uncertain_not_dependency():
    t = "user: I finished the login page. I talked with Priya about the demo on Friday."
    ext = extract_rules(t, "Rahul Mehta", NAMES)
    assert ext.dependencies == []
    assert ext.blockers == []
    assert any("Priya" in u for u in ext.uncertain_dependencies)


def test_agent_questions_are_ignored():
    t = "assistant: What did you complete yesterday?\nuser: I completed the user API."
    ext = extract_rules(t, "Rahul Mehta", NAMES)
    assert ext.yesterday_update == "I completed the user API."
    assert ext.previous_commitment_status == "completed"


def test_plan_and_expected_date_extracted():
    t = "I completed the user API. I'm planning to work on the authentication integration. Target 2026-12-20."
    ext = extract_rules(t, "Rahul Mehta", NAMES)
    assert "authentication integration" in ext.today_plan
    assert ext.expected_date == "2026-12-20"


def test_llm_output_is_validated_and_falls_back_to_rules():
    bad = lambda transcript, name: '{"employee_name": "X", "previous_commitment_status": "great"}'
    ext, method = extract_update("user: I finished the API.", "Rahul Mehta", NAMES, llm=bad)
    assert method == "rules"
    assert ext.previous_commitment_status == "completed"


def test_valid_llm_output_is_used():
    good = lambda transcript, name: '{"employee_name": "Rahul Mehta", "previous_commitment_status": "in_progress"}'
    ext, method = extract_update("user: still working", "Rahul Mehta", NAMES, llm=good)
    assert method == "llm" and ext.previous_commitment_status == "in_progress"


def test_no_performance_fields_in_output():
    ext = extract_rules("user: I finished it.", "Rahul Mehta", NAMES)
    assert not any(k in ext.model_dump() for k in ("performance", "score", "rating", "discipline"))


# --- P0: "need to <verb>" is a plan, "need <thing>" is a blocker ---------------------------

def test_need_to_do_something_is_a_plan_not_a_blocker():
    ext = extract_rules("user: I need to finish the docs today.", "Rahul Mehta", NAMES)
    assert ext.blockers == []
    assert ext.today_plan == "I need to finish the docs today."


def test_needing_a_thing_from_someone_is_still_a_blocker():
    ext = extract_rules("user: I need the API credentials from Priya.", "Rahul Mehta", NAMES)
    assert ext.blockers == ["I need the API credentials from Priya."]
    assert ext.dependencies == ["Priya Nair - API credentials"]


# --- P0: Bolna post-call extraction is the LLM source; it is validated, then rules fall back --

def bolna_payload(**fields):
    """Bolna nests values as extracted_data[category][extraction] = {objective, subjective, ...}."""
    return {"standup": {k: {"objective": v, "subjective": None, "confidence": 0.9} for k, v in fields.items()}}


def test_bolna_extraction_is_used_when_valid():
    structured = from_bolna(
        bolna_payload(
            yesterday_update="Finished the user API",
            previous_commitment_status="Completed",
            today_plan="Authentication integration",
            blockers="Waiting for frontend requirements from Priya",
            dependencies="Priya - frontend requirements",
        )
    )
    ext, method = extract_update("user: (garbled audio)", "Rahul Mehta", NAMES, structured=structured)
    assert method == "bolna"
    assert ext.previous_commitment_status == "completed"
    assert ext.blockers == ["Waiting for frontend requirements from Priya"]
    assert ext.dependencies == ["Priya Nair - frontend requirements"]


def test_bolna_extraction_reads_subjective_and_splits_lists():
    structured = from_bolna(
        {"standup": {"blockers": {"objective": None, "subjective": "Need VPN access; waiting on QA env"},
                     "expected_date": {"objective": "tomorrow"}}}
    )
    assert structured["blockers"] == ["Need VPN access", "waiting on QA env"]
    assert structured["expected_date"] is None  # not ISO, dropped rather than failing the whole update


def test_empty_or_unrelated_bolna_extraction_falls_back_to_rules():
    assert from_bolna({}) is None
    assert from_bolna({"other_category": {"x": {"objective": "y"}}}) is None
    ext, method = extract_update("user: I finished the API.", "Rahul Mehta", NAMES, structured=from_bolna({}))
    assert method == "rules" and ext.previous_commitment_status == "completed"


def test_llm_dependency_without_blocking_statement_is_downgraded_to_uncertain():
    """Rule 2 applies to LLM output too: a person named only outside a blocker is not a dependency."""
    structured = {"today_plan": "Demo prep", "dependencies": ["Priya - demo slides"], "blockers": []}
    ext, method = extract_update("user: demo prep with Priya", "Rahul Mehta", NAMES, structured=structured)
    assert method == "bolna"
    assert ext.dependencies == []
    assert any("Priya" in u for u in ext.uncertain_dependencies)
