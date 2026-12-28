// Self-check for timestamp-based remote playback advancement (`player.svelte.ts` remoteTickTimer).
// Run directly on Node 22+:
//
//     node --experimental-strip-types ui/src/lib/remoteTick.check.ts
//
// Prints "ok" and exits 0, or throws on the first broken invariant.
import assert from 'node:assert/strict';

interface RemoteState {
	hidden: boolean;
	remote: boolean;
	paused: boolean;
	duration: number;
	position: number;
	positionAt: number;
}

function tickRemote(s: RemoteState, now: number): void {
	if (s.hidden) return;
	if (!s.remote || s.paused || !s.duration || !s.positionAt) return;
	const dt = (now - s.positionAt) / 1000;
	if (dt > 0 && dt < 10) {
		s.position = Math.min(s.duration, s.position + dt);
		s.positionAt = now;
	}
}

// Advances at exactly 1x across irregular timer intervals (no double counting).
const state: RemoteState = {
	hidden: false,
	remote: true,
	paused: false,
	duration: 180,
	position: 10,
	positionAt: 1000
};
for (const t of [1250, 1500, 1750, 2000]) tickRemote(state, t);
assert.equal(state.position, 11);
assert.equal(state.positionAt, 2000);

// Calling twice at the same timestamp does not advance position.
tickRemote(state, 2000);
assert.equal(state.position, 11);

// Irregular 400ms interval advances by exactly 0.4s, not a fixed 0.25s step.
tickRemote(state, 2400);
assert.ok(Math.abs(state.position - 11.4) < 1e-9);

// Clamps at track duration.
tickRemote(state, 2400 + 5000);
tickRemote(state, 1000); // out-of-order timestamp ignored
const nearEnd: RemoteState = {
	hidden: false,
	remote: true,
	paused: false,
	duration: 12,
	position: 11.5,
	positionAt: 5000
};
tickRemote(nearEnd, 6500);
assert.equal(nearEnd.position, 12);

// Stops while hidden, paused, local, or missing duration/anchor.
const hiddenState: RemoteState = { ...state, hidden: true, position: 10, positionAt: 1000 };
tickRemote(hiddenState, 1500);
assert.equal(hiddenState.position, 10);

const pausedState: RemoteState = { ...state, paused: true, position: 10, positionAt: 1000 };
tickRemote(pausedState, 1500);
assert.equal(pausedState.position, 10);

const localState: RemoteState = { ...state, remote: false, position: 10, positionAt: 1000 };
tickRemote(localState, 1500);
assert.equal(localState.position, 10);

// Ignores stale jumps >= 10s (e.g. after system sleep).
const staleState: RemoteState = { ...state, position: 10, positionAt: 1000 };
tickRemote(staleState, 12000);
assert.equal(staleState.position, 10);

console.log('ok');
