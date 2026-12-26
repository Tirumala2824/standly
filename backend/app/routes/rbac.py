"""Runtime RBAC role, permission matrix, and role-coverage audit endpoints."""
from __future__ import annotations

import json
import re
import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from ..db import get_conn
from ..schemas import RoleIn
from ..services import rbac

router = APIRouter(prefix="/api/rbac", tags=["rbac"])


@router.get("/roles")
def get_roles(_: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    return {
        "permissions": rbac.list_permissions(conn),
        "roles": rbac.resolve_all_roles(conn),
    }


@router.post("/roles", status_code=201)
def create_role(
    body: RoleIn,
    _: dict = Depends(rbac.require_permission("roles:manage")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    role_id = re.sub(r"[^a-z0-9_]", "_", body.id.strip().lower()).strip("_")
    label = body.label.strip()
    if not role_id or not label:
        raise HTTPException(400, "Role id and label are required")
    if conn.execute("SELECT 1 FROM roles WHERE id = ?", (role_id,)).fetchone():
        raise HTTPException(409, f'Role "{role_id}" already exists')

    vis = body.visibleRoleIds if body.visibleRoleIds else [role_id]
    perms = body.permissions if body.permissions else ["dashboard:view", "brief:read"]
    rbac.validate_role_creation(conn, role_id, body.inherits, vis, perms)
    conn.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        (
            role_id,
            label,
            body.group.strip() or "custom",
            int(body.tier),
            json.dumps(body.inherits),
            body.scope,
            json.dumps(vis),
            body.tone.strip() or "#c8ff3e",
            json.dumps(perms),
        ),
    )
    conn.commit()
    rbac.invalidate_policy_cache(conn)
    created = rbac.resolve_role(conn, role_id)
    return {"role": created, "roles": rbac.resolve_all_roles(conn)}


@router.delete("/roles/{role_id}")
def delete_role(
    role_id: str,
    _: dict = Depends(rbac.require_permission("roles:manage")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    if not conn.execute("SELECT 1 FROM roles WHERE id = ?", (role_id,)).fetchone():
        raise HTTPException(404, f'Role "{role_id}" not found')
    rbac.validate_role_deletion(conn, role_id)
    conn.execute("DELETE FROM roles WHERE id = ?", (role_id,))
    conn.commit()
    rbac.invalidate_policy_cache(conn)
    return {"deleted": role_id, "roles": rbac.resolve_all_roles(conn)}


@router.get("/audit")
def role_audit(
    user: dict = Depends(rbac.require_permission("audit:read")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    directory = rbac.build_directory(conn, user)
    missing = [
        {"roleId": r["roleId"], "roleLabel": r["roleLabel"], "reason": r["reason"]}
        for r in directory["roleCoverage"]
        if not r["visible"]
    ]
    return {
        "actor": {
            "name": user["name"],
            "roleId": user["role"]["id"],
            "roleLabel": user["role"]["label"],
            "scope": user["role"]["scope"],
        },
        "definedRoleCount": len(directory["roleCoverage"]),
        "visibleRoleCount": sum(1 for r in directory["roleCoverage"] if r["visible"]),
        "missingRoles": missing,
        "roleCoverage": directory["roleCoverage"],
        "totalUsersInSource": directory["totalUsersInSource"],
        "visibleUsersCount": len(directory["visibleUsers"]),
    }
