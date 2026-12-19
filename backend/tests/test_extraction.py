from app.services.extraction import extract_rules, extract_update

NAMES = ["Rahul Mehta", "Priya Nair", "Arjun Rao"]


def test_rahul_blocked_on_priya_becomes_dependency():
    t = "user: I couldn't complete the authentication API. I'm waiting for the frontend API requirements from Priya."
    ext = extract_rules(t, "Rahul Mehta", NAMES)
    assert ext.previous_commitment_status == "not_completed"
    assert ext.blockers and "Priya" in ext.blockers[0]
    assert ext.dependencies == ["Priya - frontend API requirements"]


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
