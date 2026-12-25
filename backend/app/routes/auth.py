"""Authentication & authorized directory endpoints served directly by FastAPI."""
from __future__ import annotations

import sqlite3

from fastapi import APIRouter, Depends, HTTPException, Request, Response

from .. import config
from ..db import get_conn
from ..schemas import LoginIn
from ..services import rbac

router = APIRouter(prefix="/api/auth", tags=["auth"])


@router.get("/accounts")
def list_accounts(conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    """Demo account picker for the sign-in screen (never exposes hashes).

    Only in STANDLY_MODE=demo: listing every email and role publicly is an information leak, so in
    local and production modes this returns 404 and the sign-in screen shows a plain form.
    """
    if not config.settings.is_demo:
        raise HTTPException(404, "account listing is only available in demo mode")
    roles = rbac.resolve_all_roles(conn)
    role_map = {r["id"]: r for r in roles}
    rows = conn.execute("SELECT id, name, email, title, team, role_id FROM auth_accounts ORDER BY rowid").fetchall()
    # Demo accounts' passcodes are published in rbac.DEFAULT_ACCOUNTS; surface them only in demo mode.
    demo_passcodes = {email: code for _, _, email, _, _, _, code in rbac.DEFAULT_ACCOUNTS}
    accounts = []
    for r in rows:
        role = role_map.get(r["role_id"])
        accounts.append(
            {
                "id": r["id"],
                "name": r["name"],
                "email": r["email"],
                "title": r["title"],
                "team": r["team"],
                "roleId": r["role_id"],
                "roleLabel": role["label"] if role else r["role_id"],
                "roleGroup": role["group"] if role else "",
                "roleTone": role["tone"] if role else "#e7e9df",
                "demoPasscode": demo_passcodes.get(r["email"]),
            }
        )
    return {
        "accounts": accounts,
        "roles": roles,
        "permissions": rbac.list_permissions(conn),
    }


@router.post("/login")
def login(body: LoginIn, request: Request, response: Response, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    email = body.email.strip().lower()
    acc = conn.execute("SELECT * FROM auth_accounts WHERE email = ?", (email,)).fetchone()
    if acc is None or not rbac.verify_secret(body.passcode.strip(), acc["passcode_hash"]):
        raise HTTPException(401, "Invalid credentials")
    role = rbac.resolve_role(conn, acc["role_id"])
    if role is None:
        raise HTTPException(500, f"Role '{acc['role_id']}' missing from policy")

    token = rbac.create_session_token(
        {
            "accountId": acc["id"],
            "email": acc["email"],
            "name": acc["name"],
            "title": acc["title"],
            "team": acc["team"],
            "roleId": role["id"],
        }
    )
    is_https = request.headers.get("x-forwarded-proto") == "https" or request.url.scheme == "https"
    response.set_cookie(
        key=rbac.SESSION_COOKIE,
        value=token,
        httponly=True,
        samesite="lax",
        path="/",
        max_age=rbac.SESSION_TTL_SECONDS,
        secure=is_https,
    )
    return {
        "user": {
            "accountId": acc["id"],
            "email": acc["email"],
            "name": acc["name"],
            "title": acc["title"],
            "team": acc["team"],
            "roleId": role["id"],
            "roleLabel": role["label"],
            "roleGroup": role["group"],
            "roleTone": role["tone"],
            "scope": role["scope"],
            "permissions": role["effectivePermissions"],
            "visibleRoleIds": role["effectiveVisibleRoleIds"],
        }
    }


@router.post("/logout")
def logout(response: Response) -> dict:
    response.delete_cookie(key=rbac.SESSION_COOKIE, path="/", samesite="lax")
    return {"ok": True}


@router.get("/me")
def me(user: dict = Depends(rbac.require_session)) -> dict:
    role = user["role"]
    return {
        "accountId": user["accountId"],
        "email": user["email"],
        "name": user["name"],
        "title": user["title"],
        "team": user["team"],
        "roleId": role["id"],
        "roleLabel": role["label"],
        "roleGroup": role["group"],
        "roleTone": role["tone"],
        "scope": role["scope"],
        "permissions": role["effectivePermissions"],
        "visibleRoleIds": role["effectiveVisibleRoleIds"],
    }


@router.get("/directory")
def directory(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    result = rbac.build_directory(conn, user)
    return {
        "actor": {
            "name": user["name"],
            "email": user["email"],
            "team": user["team"],
            "roleId": user["role"]["id"],
            "roleLabel": result["actorRole"]["label"],
            "roleTone": result["actorRole"]["tone"],
            "scope": result["actorRole"]["scope"],
            "permissions": result["actorRole"]["effectivePermissions"],
            "visibleRoleIds": result["actorRole"]["effectiveVisibleRoleIds"],
        },
        "totalUsersInSource": result["totalUsersInSource"],
        "visibleUsers": result["visibleUsers"],
        "hiddenUsersCount": result["hiddenUsersCount"],
        "hiddenRoles": result["hiddenRoles"],
        "roleCoverage": result["roleCoverage"],
    }
