"""One engine per project session. Keep the protocol's result and error fields."""

import json
import os
from typing import Any

from ._native import Engine

Path = str | os.PathLike[str]
Record = dict[str, Any]
DEFAULT_PROJECT = ".matterwright"


class Error(Exception):
    operation: str
    parts: list[str]
    location: str | None
    node: str | None
    name: str
    stats: Record

    def __init__(self, message: str, **details: Any) -> None:
        super().__init__(message)
        self.message = message
        self.details = details
        self.__dict__.update(details)


def open_engine(project: Path, helper: Path | None) -> Engine:
    try:
        return Engine(project, helper)
    except (RuntimeError, TypeError, ValueError) as exc:
        raise Error(str(exc)) from exc


def _path(method: str, path: Path) -> str:
    try:
        value = os.fspath(path)
    except TypeError as exc:
        raise Error(f"{method}: path: {exc}") from exc
    if not isinstance(value, str):
        raise Error(f"{method}: path must resolve to a string")
    return value


def request(engine: Engine, action: str, **fields: Any) -> Record:
    payload = {"request": action}
    payload.update((k, v) for k, v in fields.items() if v is not None)
    try:
        response = json.loads(engine.handle(json.dumps(payload, allow_nan=False)))
    except (RuntimeError, TypeError, ValueError, OverflowError) as exc:
        raise Error(f"{action}: {exc}") from exc
    if not response["ok"]:
        raise Error(**response["error"])
    result: Record = response["result"]
    return result


class Revision:
    def __init__(self, engine: Engine, result: Record) -> None:
        self._engine = engine
        self.id: str = result["revision"]
        self.units: str = result["units"]
        self.parts: Record = result["parts"]
        self.stats: Record | None = result.get("stats")

    def _send(self, action: str, **fields: Any) -> Record:
        return request(self._engine, action, revision=self.id, **fields)

    def show(self) -> Record:
        return self._send("show")

    def review(
        self, before: "Revision | str | None" = None, address: str | None = None, stop: bool = False
    ) -> Record:
        if stop:
            return request(self._engine, "review", stop=True, before=revision_id(before), address=address)
        return self._send("review", before=revision_id(before), address=address)

    def pins(self, wait_seconds: float | None = None) -> Record:
        return self._send("pins", wait_seconds=wait_seconds)

    def describe(self, parts: list[str] | None = None, pair_budget: int | None = None) -> Record:
        """Describe parts; pair_budget caps exact self-intersection tests on box-overlapping triangle pairs."""
        return self._send("describe", parts=parts, pair_budget=pair_budget)

    def check(self, checks: list[Record], before: "Revision | str | None" = None) -> Record:
        return self._send("check", checks=checks, before=revision_id(before))

    def sheet(
        self, path: Path, before: "Revision | str | None" = None, options: Record | None = None
    ) -> Record:
        return self._send(
            "sheet", path=_path("sheet", path), before=revision_id(before), options=options
        )

    def compare(
        self, before: "Revision | str", region: Record | None = None, samples: int | None = None
    ) -> Record:
        return self._send("compare", before=revision_id(before), region=region, samples=samples)

    def export(
        self,
        path: Path,
        meters_per_unit: float | None = None,
        smooth_angle_degrees: float | None = None,
    ) -> Record:
        return self._send(
            "export",
            path=_path("export", path),
            meters_per_unit=meters_per_unit,
            smooth_angle_degrees=smooth_angle_degrees,
        )


def revision_id(value: Revision | str | None) -> str | None:
    return value.id if isinstance(value, Revision) else value


def revision(
    id_or_prefix: str, project: Path = DEFAULT_PROJECT, helper: Path | None = None
) -> Revision:
    engine = open_engine(project, helper)
    return Revision(engine, request(engine, "show", revision=id_or_prefix))


def import_file(
    path: Path,
    format: str | None = None,
    units: str | None = None,
    project: Path = DEFAULT_PROJECT,
    helper: Path | None = None,
) -> Record:
    return request(
        open_engine(project, helper),
        "import",
        path=_path("import_file", path),
        format=format,
        units=units,
    )
