from __future__ import annotations

import json
import platform
import sys
from pathlib import Path
from typing import Optional

import typer

from . import __version__
from .macos_app import MacOSAppRuntime
from .platforms.macos import MacOSBackend
from .rpa import draft_robot, validate_robot
from .session import SessionStore
from .smoke import SmokeRunner, summarize

app = typer.Typer(no_args_is_help=True)
dev_app = typer.Typer(no_args_is_help=True)
dev_smoke_app = typer.Typer(no_args_is_help=True)
dev_rpa_app = typer.Typer(no_args_is_help=True)
smoke_app = typer.Typer(no_args_is_help=True)


def backend() -> MacOSBackend:
    if platform.system() != "Darwin":
        raise typer.BadParameter("Only macOS MVP is implemented in this build.")
    return MacOSBackend(SessionStore())


def emit(data, as_json: bool = True) -> None:
    if as_json:
        typer.echo(json.dumps(data, indent=2, ensure_ascii=False))
    else:
        typer.echo(data)


def version_callback(value: bool) -> None:
    if value:
        typer.echo(__version__)
        raise typer.Exit()


@app.callback()
def root(
    version: Optional[bool] = typer.Option(
        None,
        "--version",
        callback=version_callback,
        is_eager=True,
        help="Show ADH version.",
    )
) -> None:
    pass


@dev_app.command("doctor")
def dev_doctor(json_output: bool = typer.Option(False, "--json")) -> None:
    data = backend().doctor()
    emit(data, as_json=json_output)


@dev_app.command("build-macos")
def dev_build_macos(json_output: bool = typer.Option(False, "--json")) -> None:
    result = MacOSAppRuntime().build()
    emit(result, as_json=json_output)
    if not result.get("ok"):
        raise typer.Exit(1)


@dev_app.command("install-macos")
def dev_install_macos(
    user: bool = typer.Option(False, "--user", help="Install to ~/Applications instead of .adh-dev/Applications."),
    json_output: bool = typer.Option(False, "--json"),
) -> None:
    result = MacOSAppRuntime().install(user=user)
    emit(result, as_json=json_output)
    if not result.get("ok"):
        raise typer.Exit(1)


@dev_app.command("start-app")
def dev_start_app(json_output: bool = typer.Option(False, "--json")) -> None:
    result = MacOSAppRuntime().start()
    emit(result, as_json=json_output)
    if not result.get("ok"):
        raise typer.Exit(1)


@dev_app.command("stop-app")
def dev_stop_app(json_output: bool = typer.Option(False, "--json")) -> None:
    result = MacOSAppRuntime().stop()
    emit(result, as_json=json_output)


@dev_app.command("grant")
def dev_grant(json_output: bool = typer.Option(False, "--json")) -> None:
    rt = backend().runtime
    if rt.ping().get("ok") is not True:
        started = rt.start()
        if not started.get("ok"):
            emit(started, as_json=json_output)
            raise typer.Exit(1)
    result = rt.request("permission-request", {})
    emit(result, as_json=json_output)


@dev_app.command("launch")
def dev_launch(app_name: str = typer.Option(..., "--app"), json_output: bool = typer.Option(False, "--json")) -> None:
    emit(backend().launch(app_name), as_json=json_output)


@dev_app.command("list-windows")
def dev_list_windows(app_name: str = typer.Option(None, "--app"), json_output: bool = typer.Option(False, "--json")) -> None:
    windows = [window.model_dump(mode="json") for window in backend().list_windows(app_name)]
    emit({"windows": windows}, as_json=json_output)


@dev_app.command("focus")
def dev_focus(app_name: str = typer.Option(None, "--app"), window_id: str = typer.Option(None, "--window-id"), json_output: bool = typer.Option(False, "--json")) -> None:
    emit(backend().focus(app=app_name, window_id=window_id), as_json=json_output)


@dev_app.command("observe")
def dev_observe(app_name: str = typer.Option(..., "--app"), json_output: bool = typer.Option(False, "--json")) -> None:
    obs = backend().observe(app_name)
    emit(obs.compact_json() if json_output else "\n".join(obs.tree_lines), as_json=json_output)


@dev_app.command("click")
def dev_click(
    snapshot_id: str = typer.Option(None, "--snapshot-id"),
    element_index: int = typer.Option(..., "--element-index"),
    app_name: str = typer.Option(None, "--app"),
    json_output: bool = typer.Option(False, "--json"),
) -> None:
    result = backend().click(element_index=element_index, snapshot_id=snapshot_id, app=app_name)
    emit(result.model_dump(mode="json"), as_json=json_output)
    if not result.ok:
        raise typer.Exit(1)


@dev_app.command("type-text")
def dev_type_text(text: str, app_name: str = typer.Option(None, "--app"), json_output: bool = typer.Option(False, "--json")) -> None:
    result = backend().type_text(text, app=app_name)
    emit(result.model_dump(mode="json"), as_json=json_output)
    if not result.ok:
        raise typer.Exit(1)


@dev_app.command("press-key")
def dev_press_key(
    key: str = typer.Option(None, "--key"),
    keys: str = typer.Option(None, "--keys"),
    json_output: bool = typer.Option(False, "--json"),
) -> None:
    result = backend().press_key(keys or key)
    emit(result.model_dump(mode="json"), as_json=json_output)
    if not result.ok:
        raise typer.Exit(1)


@dev_app.command("mcp")
def dev_mcp(
    self_test: bool = typer.Option(False, "--self-test"),
    app_name: str = typer.Option("TextEdit", "--app"),
    json_output: bool = typer.Option(True, "--json/--no-json"),
) -> None:
    if not self_test:
        emit({"ok": False, "error": "Only --self-test is implemented in the MVP."}, as_json=json_output)
        raise typer.Exit(1)
    emit(backend().mcp_self_test(app_name), as_json=json_output)


@dev_rpa_app.command("draft")
def dev_rpa_draft(
    session: str = typer.Option("latest", "--session"),
    out: Path = typer.Option(..., "--out"),
    json_output: bool = typer.Option(False, "--json"),
) -> None:
    store = SessionStore(session_id=session)
    emit(draft_robot(store, out), as_json=json_output)


@dev_rpa_app.command("validate")
def dev_rpa_validate(path: Path, json_output: bool = typer.Option(False, "--json")) -> None:
    result = validate_robot(path)
    emit(result, as_json=json_output)
    if not result.get("ok"):
        raise typer.Exit(1)


@dev_smoke_app.command("s0")
def dev_smoke_s0(json_output: bool = typer.Option(False, "--json")) -> None:
    result = summarize(SmokeRunner().run_s0())
    emit(result, as_json=True)
    if not result["ok"]:
        raise typer.Exit(1)


@dev_smoke_app.command("s1")
def dev_smoke_s1(
    platform_name: str = typer.Option("macos", "--platform"),
    json_output: bool = typer.Option(False, "--json"),
) -> None:
    if platform_name != "macos":
        emit({"ok": False, "error": "Only macOS MVP is implemented."}, as_json=True)
        raise typer.Exit(1)
    result = summarize(SmokeRunner().run_s1())
    emit(result, as_json=True)


@dev_smoke_app.command("all")
def dev_smoke_all() -> None:
    runner = SmokeRunner()
    s0 = summarize(runner.run_s0())
    s1 = summarize(runner.run_s1())
    result = {"ok": s0["ok"], "s0": s0, "s1": s1}
    emit(result, as_json=True)
    if not s0["ok"]:
        raise typer.Exit(1)


@dev_smoke_app.command("run")
def dev_smoke_run(case_id: str) -> None:
    result = SmokeRunner().run_case(case_id)
    emit(result.model_dump(), as_json=True)
    if case_id.startswith("S0") and not result.ok:
        raise typer.Exit(1)


@smoke_app.command("s2")
def smoke_s2() -> None:
    emit({"ok": False, "error": "S2 release smoke is outside the macOS MVP implementation."}, as_json=True)
    raise typer.Exit(1)


dev_app.add_typer(dev_smoke_app, name="smoke")
dev_app.add_typer(dev_rpa_app, name="rpa")
app.add_typer(dev_app, name="dev")
app.add_typer(smoke_app, name="smoke")


def main() -> None:
    app()
