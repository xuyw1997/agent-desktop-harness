"""Trusted Python runtime protocol primitives.

The worker and execution service are implemented in Stage 5/6; Stage 1 owns their DTO framing.
"""

from .protocol import FrameDecoder, FramingError, encode_frame

from .environment import EnvironmentSwitchRejected, reject_environment_switch, sanitize_environment
from .execution_service import PythonExecutionService
from .worker import TrustedWorker
from .worker_manager import WorkerManager

__all__ = [
    "EnvironmentSwitchRejected",
    "FrameDecoder",
    "FramingError",
    "PythonExecutionService",
    "TrustedWorker",
    "WorkerManager",
    "encode_frame",
    "reject_environment_switch",
    "sanitize_environment",
]
