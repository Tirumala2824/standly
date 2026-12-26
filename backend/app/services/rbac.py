"""Data-driven hierarchical RBAC & HMAC session auth backed by SQLite.

Prototype-grade authentication: signed session cookies and scrypt passcodes. Fine for a local demo;
put a real identity provider in front before exposing Standly publicly (see SECURITY.md).

All roles, permissions, classification rules, and salted scrypt account hashes live
in SQLite — zero hardcoded role filters in routes or frontend.
"""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
import os
import secrets
import sqlite3
import threading
import time
from collections import OrderedDict
from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import urlparse

from fastapi import Depends, HTTPException, Request

from .. import config
from ..config import InsecureConfiguration
from ..db import get_conn

SESSION_COOKIE = "standly_session"
SESSION_TTL_SECONDS = 60 * 60 * 12
MIN_PRODUCTION_SECRET_LENGTH = 32
LOGIN_WINDOW_SECONDS = 300
LOGIN_MAX_FAILURES_PER_EMAIL = 5
LOGIN_MAX_FAILURES_PER_IP = 8
_LOCALHOST_HOSTS = frozenset({"localhost", "127.0.0.1", "::1", "0.0.0.0"})

DEFAULT_PERMISSIONS = [
    ("dashboard:view", "View dashboard"),
    ("brief:read", "Read daily brief"),
    ("voice:use", "Use voice briefing"),
    ("insights:read", "Read insights & evidence"),
    ("insights:filter_all", "Filter across all teams"),
    ("team:read_all", "View all teams & roles"),
    ("team:read_own", "View own team"),
    ("team:manage", "Add engineers"),
    ("calls:read_all", "View all call records"),
    ("calls:read_own", "View own call records"),
    ("calls:initiate", "Initiate check-in calls"),
    ("commitments:verify", "Verify commitments"),
    ("executive:view", "Executive org overview"),
    ("roles:manage", "Create & manage roles"),
    ("audit:read", "View role-coverage audit"),
]

DEFAULT_ROLES = [
    ("c_level", "C-Level", "executive", 100, ["vp"], "all", ["*"], "#c8ff3e", ["roles:manage", "audit:read"]),
    ("vp", "VP", "executive", 90, ["director"], "all", ["*"], "#ffd83d", ["executive:view", "audit:read"]),
    ("director", "Director", "executive", 80, ["manager"], "all", ["*"], "#ff9b92", ["executive:view", "team:manage"]),
    (
        "manager",
        "Manager",
        "leadership",
        60,
        ["team_lead"],
        "all",
        ["manager", "team_lead", "team"],
        "#b8beff",
        ["insights:filter_all", "team:read_all", "calls:read_all", "calls:initiate", "commitments:verify"],
    ),
    (
        "team_lead",
        "Team Lead",
        "leadership",
        40,
        ["team"],
        "team",
        ["team_lead", "team"],
        "#9ce8ff",
        ["team:read_own", "calls:read_own", "calls:initiate", "commitments:verify"],
    ),
    (
        "team",
        "Team",
        "contributor",
        20,
        [],
        "self",
        ["team"],
        "#24d18e",
        ["dashboard:view", "brief:read", "voice:use", "insights:read", "calls:read_own"],
    ),
]

DEFAULT_ROLE_RULES = [
    ("c_level", ["chief", "ceo", "cto", "coo", "cpo", "c-level", "founder"], 10),
    ("vp", ["vp", "vice president", "svp", "evp"], 20),
    ("director", ["director", "head of"], 30),
    ("manager", ["manager"], 40),
    ("team_lead", ["tech lead", "team lead", "lead"], 50),
]

DEFAULT_ACCOUNTS = [
    ("org-exec-01", "Meenakshi Rao", "cto@technova.example", "Chief Technology Officer", "Executive Leadership", "c_level", "exec-cto"),
    ("org-exec-02", "Siddharth Malhotra", "vp.eng@technova.example", "VP of Engineering", "Executive Leadership", "vp", "exec-vp"),
    ("org-exec-03", "Kavita Desai", "director.platform@technova.example", "Director of Platform Engineering", "Executive Leadership", "director", "exec-dir"),
    ("org-mgr-01", "Vikramaditya Bose", "em.platform@technova.example", "Engineering Manager", "Engineering Management", "manager", "mgr-eng"),
    ("org-lead-01", "Rahul Sharma", "rahul.sharma@technova.example", "Tech Lead · Backend Development", "Backend Development", "team_lead", "lead-be"),
    ("org-team-01", "Divya Rao", "divya.rao@technova.example", "Frontend Developer · Frontend Development", "Frontend Development", "team", "team-fe"),
]


# No hard-coded fallback key. Without STANDLY_SESSION_SECRET (local/demo only) a random key is made
# per process, so sessions end when the API restarts. Production refuses to start without one.
_EPHEMERAL_SECRET = secrets.token_hex(32)


def validate_production_cors(origins: tuple[str, ...]) -> None:
    if not origins:
        raise InsecureConfiguration("production mode requires explicit HTTPS CORS_ORIGINS")
    for origin in origins:
        if not origin or "*" in origin:
            raise InsecureConfiguration("production mode does not allow wildcard or empty CORS_ORIGINS")
        parsed = urlparse(origin)
        host = (parsed.hostname or "").lower()
        if parsed.scheme != "https" or not host:
            raise InsecureConfiguration(f"production CORS origin must use https: {origin!r}")
        if host in _LOCALHOST_HOSTS or host.endswith(".localhost"):
            raise InsecureConfiguration(f"production CORS origin cannot be localhost: {origin!r}")
        if parsed.path not in ("", "/") or parsed.query or parsed.fragment:
            raise InsecureConfiguration(f"production CORS origin must not include path, query, or fragment: {origin!r}")


def check_production_secrets() -> None:
    s = config.settings
    if s.mode not in config.MODES:
        raise InsecureConfiguration(f"Invalid STANDLY_MODE={s.mode!r}; expected one of {', '.join(config.MODES)}")
    if not s.is_production:
        return
    missing: list[str] = []
    too_short: list[str] = []
    for name, value in (
        ("STANDLY_SESSION_SECRET", s.session_secret),
        ("BOLNA_WEBHOOK_SECRET", s.bolna_webhook_secret),
    ):
        if not value or not value.strip():
            missing.append(name)
        elif len(value.strip()) < MIN_PRODUCTION_SECRET_LENGTH:
            too_short.append(name)
    if missing:
        raise InsecureConfiguration(f"production mode requires {', '.join(missing)}")
    if too_short:
        raise InsecureConfiguration(
            f"production mode requires at least {MIN_PRODUCTION_SECRET_LENGTH} characters for {', '.join(too_short)}"
        )
    validate_production_cors(s.cors_origins)


def _secret() -> bytes:
    return (config.settings.session_secret or os.getenv("STANDLY_SESSION_SECRET") or _EPHEMERAL_SECRET).encode("utf-8")


def hash_secret(secret: str, salt: str | None = None) -> str:
    actual_salt = salt or secrets.token_hex(16)
    digest = hashlib.scrypt(secret.encode("utf-8"), salt=actual_salt.encode("utf-8"), n=16384, r=8, p=1, dklen=32).hex()
    return f"{actual_salt}:{digest}"


def verify_secret(secret: str, stored: str) -> bool:
    if ":" not in stored:
        return False
    salt, expected = stored.split(":", 1)
    if not salt or not expected:
        return False
    digest = hashlib.scrypt(secret.encode("utf-8"), salt=salt.encode("utf-8"), n=16384, r=8, p=1, dklen=32).hex()
    return hmac.compare_digest(digest, expected)


# Precomputed dummy scrypt hash used when an email is unknown so login runs constant-time scrypt.
DUMMY_PASSCODE_HASH = hash_secret(secrets.token_hex(16))


def seed_rbac_defaults(conn: sqlite3.Connection) -> None:
    """Idempotently populate baseline RBAC permissions, roles, rules, and scrypt-hashed accounts."""
    for key, label in DEFAULT_PERMISSIONS:
        conn.execute("INSERT OR IGNORE INTO permissions (key, label) VALUES (?, ?)", (key, label))
    for rid, label, grp, tier, inherits, scope, vis, tone, perms in DEFAULT_ROLES:
        conn.execute(
            """INSERT OR IGNORE INTO roles
               (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (rid, label, grp, tier, json.dumps(inherits), scope, json.dumps(vis), tone, json.dumps(perms)),
        )
    if conn.execute("SELECT COUNT(*) FROM role_rules").fetchone()[0] == 0:
        for rid, terms, prio in DEFAULT_ROLE_RULES:
            conn.execute(
                "INSERT INTO role_rules (role_id, match_terms, priority) VALUES (?, ?, ?)",
                (rid, json.dumps(terms), prio),
            )
    # The demo accounts have published passcodes; seed them only in explicit local or demo modes.
    accounts = DEFAULT_ACCOUNTS if config.settings.mode in ("local", "demo") else ()
    for aid, name, email, title, team, rid, raw_passcode in accounts:
        exists = conn.execute("SELECT 1 FROM auth_accounts WHERE email = ?", (email,)).fetchone()
        if not exists:
            conn.execute(
                """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
                   VALUES (?, ?, ?, ?, ?, ?, ?, 'policy_directory')""",
                (aid, name, email.lower(), title, team, rid, hash_secret(raw_passcode)),
            )
    conn.commit()
    invalidate_policy_cache(conn)


def create_session_token(payload: dict[str, Any]) -> str:
    now = int(time.time())
    full = {**payload, "iat": now, "exp": now + SESSION_TTL_SECONDS}
    encoded = base64.urlsafe_b64encode(json.dumps(full, separators=(",", ":")).encode("utf-8")).decode("ascii").rstrip("=")
    sig = base64.urlsafe_b64encode(hmac.new(_secret(), encoded.encode("ascii"), hashlib.sha256).digest()).decode("ascii").rstrip("=")
    return f"{encoded}.{sig}"


def verify_session_token(token: str | None) -> dict[str, Any] | None:
    if not token or "." not in token:
        return None
    encoded, sig = token.rsplit(".", 1)
    expected = base64.urlsafe_b64encode(hmac.new(_secret(), encoded.encode("ascii"), hashlib.sha256).digest()).decode("ascii").rstrip("=")
    if not hmac.compare_digest(sig, expected):
        return None
    padded = encoded + "=" * (-len(encoded) % 4)
    try:
        data = json.loads(base64.urlsafe_b64decode(padded).decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        return None
    if not isinstance(data, dict) or data.get("exp", 0) < int(time.time()):
        return None
    return data


def hash_session_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def cleanup_expired_sessions(conn: sqlite3.Connection, now: int | None = None) -> int:
    cutoff = int(time.time()) if now is None else now
    cur = conn.execute("DELETE FROM auth_sessions WHERE expires_at <= ?", (cutoff,))
    conn.commit()
    return cur.rowcount


def create_session(
    conn: sqlite3.Connection,
    account_id: str,
    ttl_seconds: int = SESSION_TTL_SECONDS,
    now: int | None = None,
) -> str:
    ts = int(time.time()) if now is None else now
    token = secrets.token_urlsafe(32)
    token_hash = hash_session_token(token)
    conn.execute("DELETE FROM auth_sessions WHERE expires_at <= ?", (ts,))
    conn.execute(
        """INSERT INTO auth_sessions (token_hash, account_id, created_at, expires_at, revoked_at)
           VALUES (?, ?, ?, ?, NULL)""",
        (token_hash, account_id, ts, ts + ttl_seconds),
    )
    conn.commit()
    return token


def revoke_session(conn: sqlite3.Connection, token: str | None, now: int | None = None) -> bool:
    if not token:
        return False
    ts = int(time.time()) if now is None else now
    token_hash = hash_session_token(token)
    cur = conn.execute(
        "UPDATE auth_sessions SET revoked_at = ? WHERE token_hash = ? AND revoked_at IS NULL",
        (ts, token_hash),
    )
    conn.commit()
    return cur.rowcount > 0


def extract_session_token(request: Request) -> str | None:
    token = request.cookies.get(SESSION_COOKIE)
    if not token:
        auth = request.headers.get("authorization", "")
        if auth.lower().startswith("bearer "):
            token = auth[7:].strip()
    return token or None


def cleanup_expired_login_attempts(conn: sqlite3.Connection, now: int | None = None) -> int:
    ts = int(time.time()) if now is None else now
    cutoff = ts - LOGIN_WINDOW_SECONDS
    cur = conn.execute("DELETE FROM login_attempts WHERE attempted_at <= ?", (cutoff,))
    conn.commit()
    return cur.rowcount


def check_login_throttle(
    conn: sqlite3.Connection,
    ip: str,
    email: str,
    now: int | None = None,
) -> int | None:
    ts = int(time.time()) if now is None else now
    window_start = ts - LOGIN_WINDOW_SECONDS
    email_row = conn.execute(
        "SELECT COUNT(*) AS cnt, MIN(attempted_at) AS oldest FROM login_attempts WHERE email = ? AND attempted_at > ?",
        (email, window_start),
    ).fetchone()
    ip_row = conn.execute(
        "SELECT COUNT(*) AS cnt, MIN(attempted_at) AS oldest FROM login_attempts WHERE client_ip = ? AND attempted_at > ?",
        (ip, window_start),
    ).fetchone()
    retry_after: int | None = None
    if email_row and int(email_row["cnt"]) >= LOGIN_MAX_FAILURES_PER_EMAIL and email_row["oldest"] is not None:
        retry_after = max(1, int(email_row["oldest"]) + LOGIN_WINDOW_SECONDS - ts)
    if ip_row and int(ip_row["cnt"]) >= LOGIN_MAX_FAILURES_PER_IP and ip_row["oldest"] is not None:
        ip_retry = max(1, int(ip_row["oldest"]) + LOGIN_WINDOW_SECONDS - ts)
        retry_after = max(retry_after or 0, ip_retry)
    return retry_after


def record_failed_login(
    conn: sqlite3.Connection,
    ip: str,
    email: str,
    now: int | None = None,
) -> None:
    ts = int(time.time()) if now is None else now
    conn.execute("DELETE FROM login_attempts WHERE attempted_at <= ?", (ts - LOGIN_WINDOW_SECONDS,))
    conn.execute(
        "INSERT INTO login_attempts (client_ip, email, attempted_at) VALUES (?, ?, ?)",
        (ip, email, ts),
    )
    conn.commit()


def clear_login_failures(conn: sqlite3.Connection, ip: str, email: str) -> None:
    conn.execute("DELETE FROM login_attempts WHERE client_ip = ? AND email = ?", (ip, email))
    conn.commit()


_MAX_TRACKED_CONNECTIONS = 256
_POLICY_CACHE_LOCK = threading.RLock()
_POLICY_CACHE_GENERATION = 0


@dataclass
class _PolicySnapshot:
    roles: dict[str, dict[str, Any]]
    resolved_roles: dict[str, dict[str, Any]]
    rules: tuple[tuple[str, tuple[str, ...]], ...]
    file_sig: tuple[Any, ...] | None
    conn_versions: OrderedDict[int, tuple[int, int]] = field(default_factory=OrderedDict)


_POLICY_CACHE: dict[str, _PolicySnapshot] = {}


def _clone_role(role: dict[str, Any]) -> dict[str, Any]:
    cloned = dict(role)
    cloned["inherits"] = list(role["inherits"])
    cloned["visibleRoleIds"] = list(role["visibleRoleIds"])
    cloned["permissions"] = list(role["permissions"])
    if "effectivePermissions" in role:
        cloned["effectivePermissions"] = list(role["effectivePermissions"])
    if "effectiveVisibleRoleIds" in role:
        cloned["effectiveVisibleRoleIds"] = list(role["effectiveVisibleRoleIds"])
    return cloned


def _db_cache_key(conn: sqlite3.Connection) -> str | None:
    """Return canonical resolved SQLite file path, or None for :memory:/temporary databases."""
    attached = getattr(conn, "db_path", _MISSING_DB_PATH)
    if attached is not _MISSING_DB_PATH:
        if not attached or attached == ":memory:" or str(attached).startswith("file::memory:"):
            return None
        return str(attached)
    for row in conn.execute("PRAGMA database_list").fetchall():
        if row[1] == "main":
            file_path = row[2]
            if not file_path or file_path == ":memory:":
                return None
            return os.path.realpath(file_path)
    return None


_MISSING_DB_PATH = object()


def _db_file_signature(db_path: str) -> tuple[Any, ...]:
    """Capture filesystem revision markers (stat + SQLite header change counter / WAL header)."""
    parts: list[Any] = []
    for suffix in ("", "-wal"):
        fp = db_path + suffix
        try:
            st = os.stat(fp)
            if suffix == "-wal" and st.st_size == 0:
                parts.append(None)
                continue
            header: bytes = b""
            if suffix == "" and st.st_size >= 28:
                with open(fp, "rb") as fh:
                    fh.seek(24)
                    header = fh.read(4)
            elif suffix == "-wal" and st.st_size >= 32:
                with open(fp, "rb") as fh:
                    header = fh.read(32)
            parts.append((st.st_ino, st.st_size, st.st_mtime_ns, header))
        except OSError:
            parts.append(None)
    return tuple(parts)


def _data_version(conn: sqlite3.Connection) -> int:
    row = conn.execute("PRAGMA data_version").fetchone()
    return int(row[0]) if row is not None else 0


def invalidate_policy_cache(conn: sqlite3.Connection | None = None) -> None:
    """Invalidate cached RBAC policy for a specific database connection or all databases."""
    global _POLICY_CACHE_GENERATION
    with _POLICY_CACHE_LOCK:
        _POLICY_CACHE_GENERATION += 1
        if conn is None:
            _POLICY_CACHE.clear()
            return
        key = _db_cache_key(conn)
        if key is not None:
            _POLICY_CACHE.pop(key, None)


def _resolve_roles_map(roles: dict[str, dict[str, Any]]) -> dict[str, dict[str, Any]]:
    resolved: dict[str, dict[str, Any]] = {}

    def walk(rid: str, visited: set[str], perms: set[str], vis: set[str]) -> None:
        if rid in visited or rid not in roles:
            return
        visited.add(rid)
        r = roles[rid]
        perms.update(r["permissions"])
        vis.update(r["visibleRoleIds"])
        for parent in r["inherits"]:
            walk(parent, visited, perms, vis)

    for role_id, base in roles.items():
        perms: set[str] = set()
        vis: set[str] = set()
        walk(role_id, set(), perms, vis)
        resolved[role_id] = {
            **base,
            "effectivePermissions": sorted(perms),
            "effectiveVisibleRoleIds": ["*"] if "*" in vis else sorted(vis),
        }
    return resolved


def _load_policy_snapshot(conn: sqlite3.Connection, file_sig: tuple[Any, ...] | None = None) -> _PolicySnapshot:
    rows = conn.execute("SELECT * FROM roles ORDER BY tier DESC, label ASC").fetchall()
    roles: dict[str, dict[str, Any]] = {}
    for r in rows:
        roles[r["id"]] = {
            "id": r["id"],
            "label": r["label"],
            "group": r["role_group"],
            "tier": int(r["tier"]),
            "inherits": json.loads(r["inherits"]),
            "scope": r["scope"],
            "visibleRoleIds": json.loads(r["visible_role_ids"]),
            "tone": r["tone"],
            "permissions": json.loads(r["permissions"]),
        }
    rule_rows = conn.execute("SELECT role_id, match_terms FROM role_rules ORDER BY priority ASC, id ASC").fetchall()
    rules = tuple(
        (str(r["role_id"]), tuple(str(t).lower() for t in json.loads(r["match_terms"])))
        for r in rule_rows
    )
    return _PolicySnapshot(
        roles=roles,
        resolved_roles=_resolve_roles_map(roles),
        rules=rules,
        file_sig=file_sig,
    )


def _record_conn_version(entry: _PolicySnapshot, conn_id: int, version: tuple[int, int]) -> None:
    entry.conn_versions[conn_id] = version
    entry.conn_versions.move_to_end(conn_id)
    while len(entry.conn_versions) > _MAX_TRACKED_CONNECTIONS:
        entry.conn_versions.popitem(last=False)


def _get_policy_snapshot(conn: sqlite3.Connection) -> _PolicySnapshot:
    cache_key = _db_cache_key(conn)
    if cache_key is None or (conn.in_transaction and conn.total_changes > 0):
        return _load_policy_snapshot(conn)

    conn_id = id(conn)
    dv = _data_version(conn)
    changes = conn.total_changes
    file_sig = _db_file_signature(cache_key)

    with _POLICY_CACHE_LOCK:
        gen = _POLICY_CACHE_GENERATION
        entry = _POLICY_CACHE.get(cache_key)
        if entry is not None and entry.file_sig == file_sig:
            recorded = entry.conn_versions.get(conn_id)
            if recorded is not None:
                if recorded == (dv, changes):
                    entry.conn_versions.move_to_end(conn_id)
                    return entry
            elif changes == 0:
                _record_conn_version(entry, conn_id, (dv, changes))
                return entry

    snapshot = _load_policy_snapshot(conn, file_sig=file_sig)
    _record_conn_version(snapshot, conn_id, (dv, changes))

    with _POLICY_CACHE_LOCK:
        if _POLICY_CACHE_GENERATION == gen and not conn.in_transaction:
            _POLICY_CACHE[cache_key] = snapshot
    return snapshot


def _classify_role_from_snapshot(snapshot: _PolicySnapshot, role_text: str | None) -> dict[str, Any]:
    hay = (role_text or "").lower()
    for role_id, terms in snapshot.rules:
        if any(t in hay for t in terms) and role_id in snapshot.roles:
            return snapshot.roles[role_id]
    return snapshot.roles.get("team") or next(iter(snapshot.roles.values()))


def _raw_roles(conn: sqlite3.Connection) -> dict[str, dict[str, Any]]:
    snapshot = _get_policy_snapshot(conn)
    return {rid: _clone_role(role) for rid, role in snapshot.roles.items()}


def resolve_role(conn: sqlite3.Connection, role_id: str) -> dict[str, Any] | None:
    snapshot = _get_policy_snapshot(conn)
    resolved = snapshot.resolved_roles.get(role_id)
    return _clone_role(resolved) if resolved is not None else None


def resolve_all_roles(conn: sqlite3.Connection) -> list[dict[str, Any]]:
    snapshot = _get_policy_snapshot(conn)
    return [_clone_role(role) for role in snapshot.resolved_roles.values()]


def list_permissions(conn: sqlite3.Connection) -> list[dict[str, str]]:
    return [dict(r) for r in conn.execute("SELECT key, label FROM permissions ORDER BY key")]


def parse_team(role_text: str | None) -> str:
    if not role_text:
        return ""
    parts = [p.strip() for p in role_text.split("·") if p.strip()]
    return parts[-1] if len(parts) > 1 else ""


def _load_role_rules(conn: sqlite3.Connection) -> list[tuple[str, tuple[str, ...]]]:
    snapshot = _get_policy_snapshot(conn)
    return list(snapshot.rules)


def _classify_role_with_data(
    role_text: str | None,
    roles: dict[str, dict[str, Any]],
    rules: Iterable[tuple[str, tuple[str, ...]]],
) -> dict[str, Any]:
    hay = (role_text or "").lower()
    for role_id, terms in rules:
        if any(t in hay for t in terms) and role_id in roles:
            return roles[role_id]
    return roles.get("team") or next(iter(roles.values()))


def classify_employee_role(
    conn: sqlite3.Connection,
    role_text: str | None,
    *,
    roles: dict[str, dict[str, Any]] | None = None,
    rules: list[tuple[str, tuple[str, ...]]] | None = None,
) -> dict[str, Any]:
    if roles is not None and rules is not None:
        return _clone_role(_classify_role_with_data(role_text, roles, rules))
    snapshot = _get_policy_snapshot(conn)
    loaded_roles = roles if roles is not None else snapshot.roles
    loaded_rules: Iterable[tuple[str, tuple[str, ...]]] = rules if rules is not None else snapshot.rules
    return _clone_role(_classify_role_with_data(role_text, loaded_roles, loaded_rules))


def has_permission(user: dict[str, Any], permission: str) -> bool:
    return permission in user["role"]["effectivePermissions"]


def require_session(request: Request, conn: sqlite3.Connection = Depends(get_conn)) -> dict[str, Any]:
    token = extract_session_token(request)
    if not token:
        raise HTTPException(401, "Authentication required")
    now = int(time.time())
    row = conn.execute(
        """SELECT a.id AS account_id, a.email, a.name, a.title, a.team, a.role_id
           FROM auth_sessions s
           JOIN auth_accounts a ON a.id = s.account_id
           WHERE s.token_hash = ? AND s.revoked_at IS NULL AND s.expires_at > ?""",
        (hash_session_token(token), now),
    ).fetchone()
    if row is None:
        raise HTTPException(401, "Authentication required")
    role = resolve_role(conn, str(row["role_id"]))
    if role is None:
        raise HTTPException(401, "Role no longer exists")
    return {
        "accountId": row["account_id"],
        "email": row["email"],
        "name": row["name"],
        "title": row["title"],
        "team": row["team"],
        "roleId": role["id"],
        "role": role,
    }


def require_permission(permission: str):
    def _dep(user: dict[str, Any] = Depends(require_session)) -> dict[str, Any]:
        if not has_permission(user, permission):
            raise HTTPException(
                403,
                f'Forbidden: role "{user["role"]["label"]}" lacks permission "{permission}"',
            )
        return user

    return _dep


def require_any_permission(*permissions: str):
    if not permissions:
        raise ValueError("require_any_permission requires at least one permission")

    def _dep(user: dict[str, Any] = Depends(require_session)) -> dict[str, Any]:
        if not any(has_permission(user, permission) for permission in permissions):
            required = " or ".join(f'"{permission}"' for permission in permissions)
            raise HTTPException(
                403,
                f'Forbidden: role "{user["role"]["label"]}" lacks permission {required}',
            )
        return user

    return _dep


def evaluate_visibility(actor: dict[str, Any], target: dict[str, Any]) -> tuple[bool, str | None]:
    role = actor["role"]
    sees_all_roles = "*" in role["effectiveVisibleRoleIds"]
    if not sees_all_roles and target["roleId"] not in role["effectiveVisibleRoleIds"]:
        return (
            False,
            f'Not permitted for role "{role["label"]}" — requires visibility of "{target["roleLabel"]}"',
        )

    scope = role["scope"]
    if scope == "all":
        return True, None

    if scope == "team":
        if target["team"] and actor["team"] and target["team"].lower() == actor["team"].lower():
            return True, None
        if target["name"].lower() == actor["name"].lower():
            return True, None
        return (
            False,
            f'Not permitted for scope "team" ({actor["team"] or "unassigned"}) — record belongs to "{target["team"] or "other team"}"',
        )

    if target["name"].lower() == actor["name"].lower():
        return True, None
    return (
        False,
        f'Not permitted for scope "self" — "{role["label"]}" can only view their own record',
    )


def build_directory(conn: sqlite3.Connection, actor: dict[str, Any]) -> dict[str, Any]:
    snapshot = _get_policy_snapshot(conn)
    roles_map = snapshot.roles
    merged: dict[str, dict[str, Any]] = {}

    for row in conn.execute("SELECT * FROM employees ORDER BY id").fetchall():
        matched = _classify_role_from_snapshot(snapshot, row["role"])
        key = row["name"].strip().lower()
        merged[key] = {
            "id": f"emp-{row['id']}",
            "name": row["name"],
            "title": row["role"] or matched["label"],
            "team": parse_team(row["role"]),
            "roleId": matched["id"],
            "roleLabel": matched["label"],
            "roleGroup": matched["group"],
            "roleTier": matched["tier"],
            "roleTone": matched["tone"],
            "source": "backend_api",
            "phone": row["phone"],
            "consent": bool(row["consent"]),
            "callingWindow": f"{row['calling_window_start']}–{row['calling_window_end']}",
            "backendEmployeeId": int(row["id"]),
        }

    for acc in conn.execute("SELECT id, name, email, title, team, role_id FROM auth_accounts ORDER BY id").fetchall():
        r = roles_map.get(acc["role_id"]) or _classify_role_from_snapshot(snapshot, acc["title"])
        key = acc["name"].strip().lower()
        existing = merged.get(key)
        if existing:
            take_acc_role = r["tier"] >= existing["roleTier"]
            merged[key] = {
                **existing,
                "email": acc["email"],
                "source": "both",
                "roleId": r["id"] if take_acc_role else existing["roleId"],
                "roleLabel": r["label"] if take_acc_role else existing["roleLabel"],
                "roleGroup": r["group"] if take_acc_role else existing["roleGroup"],
                "roleTier": max(r["tier"], existing["roleTier"]),
                "roleTone": r["tone"] if take_acc_role else existing["roleTone"],
                "team": existing["team"] or acc["team"],
            }
        else:
            merged[key] = {
                "id": acc["id"],
                "name": acc["name"],
                "title": acc["title"],
                "team": acc["team"],
                "roleId": r["id"],
                "roleLabel": r["label"],
                "roleGroup": r["group"],
                "roleTier": r["tier"],
                "roleTone": r["tone"],
                "source": "policy_directory",
                "email": acc["email"],
            }

    all_users = sorted(merged.values(), key=lambda u: (-u["roleTier"], u["name"]))
    visible: list[dict[str, Any]] = []
    hidden_by_role: dict[str, dict[str, Any]] = {}
    totals_by_role: dict[str, int] = {}
    visible_by_role: dict[str, int] = {}

    for u in all_users:
        rid = u["roleId"]
        totals_by_role[rid] = totals_by_role.get(rid, 0) + 1
        allowed, reason = evaluate_visibility(actor, u)
        if allowed:
            visible.append(u)
            visible_by_role[rid] = visible_by_role.get(rid, 0) + 1
        else:
            entry = hidden_by_role.setdefault(
                rid,
                {"role": roles_map[rid], "count": 0, "reasons": set()},
            )
            entry["count"] += 1
            if reason:
                entry["reasons"].add(reason)

    hidden_roles = [
        {
            "roleId": e["role"]["id"],
            "roleLabel": e["role"]["label"],
            "roleGroup": e["role"]["group"],
            "count": e["count"],
            "reason": " · ".join(sorted(e["reasons"])),
        }
        for e in sorted(hidden_by_role.values(), key=lambda x: -x["role"]["tier"])
    ]

    actor_role = actor["role"]
    sees_all_roles = "*" in actor_role["effectiveVisibleRoleIds"]
    role_coverage = []
    for r in sorted(roles_map.values(), key=lambda x: (-x["tier"], x["label"])):
        total_c = totals_by_role.get(r["id"], 0)
        vis_c = visible_by_role.get(r["id"], 0)
        role_allowed = sees_all_roles or r["id"] in actor_role["effectiveVisibleRoleIds"]
        coverage_reason: str | None = None
        if not role_allowed:
            coverage_reason = f'Not permitted for role "{actor_role["label"]}"'
        elif total_c > 0 and vis_c == 0:
            coverage_reason = f'Not permitted for scope "{actor_role["scope"]}" ({actor["team"] or actor["name"]})'
        elif total_c == 0:
            coverage_reason = "No user records assigned to this role yet"
        role_coverage.append(
            {
                "roleId": r["id"],
                "roleLabel": r["label"],
                "roleGroup": r["group"],
                "roleTier": r["tier"],
                "roleTone": r["tone"],
                "totalCount": total_c,
                "visibleCount": vis_c,
                "hiddenCount": max(0, total_c - vis_c),
                "visible": role_allowed and (total_c == 0 or vis_c > 0),
                "reason": coverage_reason,
            }
        )

    return {
        "actorRole": actor_role,
        "totalUsersInSource": len(all_users),
        "visibleUsers": visible,
        "hiddenUsersCount": len(all_users) - len(visible),
        "hiddenRoles": hidden_roles,
        "roleCoverage": role_coverage,
        "allowedNames": {u["name"].lower() for u in visible},
        "allowedBackendIds": {int(u["backendEmployeeId"]) for u in visible if u.get("backendEmployeeId")},
    }


def get_scope(conn: sqlite3.Connection, user: dict[str, Any]) -> dict[str, set]:
    """Return the caller's authorized employee IDs and lowercase names."""
    directory = build_directory(conn, user)
    return {
        "allowedBackendIds": directory["allowedBackendIds"],
        "allowedNames": directory["allowedNames"],
    }


def require_scope(
    user: dict[str, Any] = Depends(require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict[str, set]:
    """FastAPI dependency returning the caller's authorized backend IDs and names."""
    return get_scope(conn, user)


def is_insight_visible(employees: Iterable[str], allowed_names: set[str]) -> bool:
    """Return True if at least one employee named in an insight is within allowed_names."""
    return any(isinstance(e, str) and e.lower() in allowed_names for e in employees)


def require_employee_in_scope(
    conn: sqlite3.Connection,
    user: dict[str, Any],
    employee_id: int,
    *,
    scope: dict[str, set] | None = None,
) -> None:
    """Ensure an employee exists and is within the caller's RBAC scope, masking out-of-scope with 404."""
    allowed_ids = (scope if scope is not None else get_scope(conn, user))["allowedBackendIds"]
    if employee_id not in allowed_ids or not conn.execute("SELECT 1 FROM employees WHERE id = ?", (employee_id,)).fetchone():
        raise HTTPException(404, "employee not found")


def require_role_update_in_scope(
    conn: sqlite3.Connection,
    user: dict[str, Any],
    role_text: str | None,
    employee_name: str,
) -> None:
    """Ensure a target employee role string remains within the caller's RBAC visibility and scope."""
    matched = classify_employee_role(conn, role_text)
    target = {
        "name": employee_name,
        "team": parse_team(role_text),
        "roleId": matched["id"],
        "roleLabel": matched["label"],
    }
    allowed, reason = evaluate_visibility(user, target)
    if not allowed:
        raise HTTPException(403, reason or "Forbidden: target role is outside your RBAC scope")


def require_commitment_in_scope(
    conn: sqlite3.Connection,
    user: dict[str, Any],
    commitment_id: int,
    *,
    scope: dict[str, set] | None = None,
) -> sqlite3.Row:
    """Ensure a commitment exists and belongs to an employee within the caller's RBAC scope."""
    allowed_ids = (scope if scope is not None else get_scope(conn, user))["allowedBackendIds"]
    row = conn.execute("SELECT employee_id, status FROM commitments WHERE id = ?", (commitment_id,)).fetchone()
    if row is None or int(row["employee_id"]) not in allowed_ids:
        raise HTTPException(404, "commitment not found")
    return row


def require_promise_in_scope(
    conn: sqlite3.Connection,
    user: dict[str, Any],
    promise_id: int,
    *,
    scope: dict[str, set] | None = None,
) -> sqlite3.Row:
    """Ensure a promise exists and either its owner or beneficiary is within the caller's RBAC scope."""
    allowed_ids = (scope if scope is not None else get_scope(conn, user))["allowedBackendIds"]
    row = conn.execute(
        "SELECT id, owner_id, beneficiary_id, state FROM promises WHERE id = ?",
        (promise_id,),
    ).fetchone()
    if row is None or (int(row["owner_id"]) not in allowed_ids and int(row["beneficiary_id"]) not in allowed_ids):
        raise HTTPException(404, "promise not found")
    return row


def require_alias_in_scope(
    conn: sqlite3.Connection,
    user: dict[str, Any],
    employee_id: int,
    speaker_id: int | None = None,
    *,
    scope: dict[str, set] | None = None,
) -> None:
    """Ensure target employee_id and speaker_id are authorized for the caller's RBAC scope.

    Global aliases (``speaker_id is None``) apply across all teams and require an org-wide role
    (``scope == "all"``).
    """
    allowed_ids = (scope if scope is not None else get_scope(conn, user))["allowedBackendIds"]
    if employee_id not in allowed_ids or not conn.execute("SELECT 1 FROM employees WHERE id = ?", (employee_id,)).fetchone():
        raise HTTPException(404, "employee not found")
    if speaker_id is None:
        if user["role"]["scope"] != "all":
            raise HTTPException(
                403,
                f'Forbidden: role "{user["role"]["label"]}" cannot create global aliases',
            )
    elif (
        speaker_id not in allowed_ids or not conn.execute("SELECT 1 FROM employees WHERE id = ?", (speaker_id,)).fetchone()
    ):
        raise HTTPException(404, "speaker not found")


def _has_inheritance_cycle(graph: dict[str, list[str]], start_role_id: str) -> bool:
    visiting: set[str] = set()
    visited: set[str] = set()

    def dfs(node: str) -> bool:
        if node in visiting:
            return True
        if node in visited:
            return False
        visiting.add(node)
        for parent in graph.get(node, ()):
            if dfs(parent):
                return True
        visiting.remove(node)
        visited.add(node)
        return False

    return dfs(start_role_id)


def validate_role_creation(
    conn: sqlite3.Connection,
    role_id: str,
    inherits: Iterable[str],
    visible_role_ids: Iterable[str],
    permissions: Iterable[str],
) -> None:
    """Validate permissions, role references, and acyclicity before creating a role."""
    known_permissions = {r["key"] for r in conn.execute("SELECT key FROM permissions")}
    unknown_permissions = sorted({p for p in permissions if p not in known_permissions})
    if unknown_permissions:
        raise HTTPException(400, f"Unknown permission(s): {', '.join(unknown_permissions)}")

    existing_roles = _raw_roles(conn)
    inherits_list = list(inherits)
    if role_id in inherits_list:
        raise HTTPException(400, f'Role "{role_id}" cannot inherit from itself')

    unknown_inherits = sorted({rid for rid in inherits_list if rid not in existing_roles})
    if unknown_inherits:
        raise HTTPException(400, f"Unknown inherited role(s): {', '.join(unknown_inherits)}")

    graph = {rid: list(role["inherits"]) for rid, role in existing_roles.items()}
    graph[role_id] = inherits_list
    if _has_inheritance_cycle(graph, role_id):
        raise HTTPException(400, f'Inheritance cycle detected for role "{role_id}"')

    unknown_visible = sorted(
        {rid for rid in visible_role_ids if rid != "*" and rid != role_id and rid not in existing_roles}
    )
    if unknown_visible:
        raise HTTPException(400, f"Unknown visible role(s): {', '.join(unknown_visible)}")


def validate_role_deletion(conn: sqlite3.Connection, role_id: str) -> None:
    """Prevent deleting the fallback team role or any role referenced by accounts, roles, or rules."""
    if role_id == "team":
        raise HTTPException(409, 'Cannot delete fallback role "team"')

    if conn.execute("SELECT 1 FROM auth_accounts WHERE role_id = ?", (role_id,)).fetchone():
        raise HTTPException(409, f'Cannot delete role "{role_id}" while accounts still reference it')

    roles = _raw_roles(conn)
    inheriting = sorted(rid for rid, role in roles.items() if rid != role_id and role_id in role["inherits"])
    if inheriting:
        raise HTTPException(409, f'Cannot delete role "{role_id}" while inherited by: {", ".join(inheriting)}')

    visible_refs = sorted(rid for rid, role in roles.items() if rid != role_id and role_id in role["visibleRoleIds"])
    if visible_refs:
        raise HTTPException(
            409,
            f'Cannot delete role "{role_id}" while referenced in visibleRoleIds by: {", ".join(visible_refs)}',
        )

    if conn.execute("SELECT 1 FROM role_rules WHERE role_id = ?", (role_id,)).fetchone():
        raise HTTPException(409, f'Cannot delete role "{role_id}" while classification rules still reference it')

