"""Ctrl-C stops a long call: between batches of draws the engine asks Python whether a signal is
waiting; Python runs the signal's handler, and when the handler raises, the engine stops (with no
result) and the exception propagates.

The tests send SIGINT to this process from another thread, with a handler of their own in place of
Python's (which raises KeyboardInterrupt), so that nothing else is interrupted. Windows has no
SIGINT from another thread, so they are skipped there.
"""

import os
import signal
import sys
import threading
import time
import unittest

from applyverbalautopsy import metrics

CAUSES = ["a", "b", "c"]
TRUTH = [0, 1, 2, 0, 1, 2, 0, 1]
CALLS = [[0, 1, 2], [1, 0, 2], [2, 1, 0], [1, 0, 2], [1, 2, 0], [0, 2, 1], [0, 1, 2], [-1, -1, -1]]

# Seconds before the signal, and the most a stop may take after it (a batch of draws takes well
# under a second; the bound leaves room for slow machines).
AFTER = 0.5
BOUND = 5.0


class Stop(Exception):
    """What the tests' SIGINT handler raises."""


def stop(signum, frame):
    raise Stop


@unittest.skipIf(sys.platform == "win32", "no SIGINT from another thread on Windows")
class TestCtrlC(unittest.TestCase):
    def setUp(self):
        self.previous = signal.signal(signal.SIGINT, stop)

    def tearDown(self):
        signal.signal(signal.SIGINT, self.previous)

    def interrupt(self, call):
        """Sends SIGINT after AFTER seconds, runs the call, and checks that the call itself was
        stopped, and promptly."""
        timer = threading.Timer(AFTER, os.kill, (os.getpid(), signal.SIGINT))
        ended = False
        started = time.monotonic()
        timer.start()
        try:
            call()
            ended = True
            time.sleep(60)  # if the call ended first, the signal arrives here
        except Stop:
            pass
        finally:
            timer.cancel()
            timer.join()
        seconds = time.monotonic() - started
        self.assertFalse(ended, "the call ended before the signal")
        self.assertLess(seconds, AFTER + BOUND)

    def test_a_fixed_count_simulation_stops(self):
        # 20 million draws take tens of seconds; each chunk between checks is 40,000 draws.
        for threads in (1, 2):
            with self.subTest(threads=threads):
                self.interrupt(
                    lambda t=threads: metrics.chance_csmf_accuracy(
                        50, draws=20_000_000, seed=1, threads=t
                    )
                )

    def test_scoring_stops(self):
        d = metrics.Deaths(CAUSES, TRUTH, CALLS)
        long = metrics.Design(se_target=1e-9, max_draws=4_000_000)
        for threads in (1, 2):
            with self.subTest(threads=threads):
                self.interrupt(
                    lambda t=threads: metrics.score(
                        d, "counted", 1, design=long, legacy=False, threads=t
                    )
                )

    def test_a_joint_method_in_python_stops(self):
        d = metrics.Deaths(CAUSES, TRUTH, CALLS)
        long = metrics.Design(se_target=1e-9)  # 1,000 draws at each scale: 40 s of sleeping

        def slow(positions):
            time.sleep(0.01)
            return [1 / 3] * 3

        self.interrupt(
            lambda: metrics.joint_gain(d, "joint", 1, design=long, csmf_of=slow, threads=1)
        )

    def test_nothing_is_left_pending(self):
        self.interrupt(
            lambda: metrics.chance_csmf_accuracy(50, draws=20_000_000, seed=1, threads=1)
        )
        # The next call runs to its end, with the value it has without any signal.
        signal.signal(signal.SIGINT, self.previous)
        self.assertEqual(
            metrics.chance_csmf_accuracy(5, draws=1000, seed=1, threads=1),
            metrics.chance_csmf_accuracy(5, draws=1000, seed=1, threads=2),
        )


class TestInterruptedMethod(unittest.TestCase):
    """Without a signal: an interrupt raised inside a joint method stops the call at once and
    propagates (as Ctrl-C does while the method runs)."""

    def test_keyboard_interrupt_in_the_method_propagates(self):
        d = metrics.Deaths(CAUSES, TRUTH, CALLS)
        calls = []

        def interrupted(positions):
            calls.append(len(positions))
            if len(calls) == 3:
                raise KeyboardInterrupt
            return [1 / 3] * 3

        design = metrics.Design(joint_batch=2, joint_max_draws=50)
        with self.assertRaises(KeyboardInterrupt):
            metrics.joint_gain(d, "joint", 1, design=design, csmf_of=interrupted, threads=2)
        self.assertEqual(len(calls), 3)


if __name__ == "__main__":
    unittest.main()
