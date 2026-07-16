from __future__ import annotations

from adh.ipc import NamedPipeTransport, WindowsPipeClient, resolve_dev_endpoint
from adh.sdk.models import DoctorReport, JSONValue
from adh.sdk.protocol import doctor_report


class WindowsBackend:
    def __init__(self, client: WindowsPipeClient | None = None):
        if client is None:
            endpoint = resolve_dev_endpoint()
            client = WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity)
        self.client = client

    def doctor(self) -> DoctorReport:
        value = self.client.request("doctor")
        if not isinstance(value, dict):
            raise TypeError("doctor response must be an object")
        return doctor_report(value)

    def status(self) -> dict[str, JSONValue]:
        value = self.client.request("daemon.status")
        if not isinstance(value, dict):
            raise TypeError("daemon.status response must be an object")
        return value

    def driver_status(self) -> dict[str, JSONValue]:
        value = self.client.request("driver.status")
        if not isinstance(value, dict):
            raise TypeError("driver.status response must be an object")
        return value


__all__ = ["WindowsBackend"]
