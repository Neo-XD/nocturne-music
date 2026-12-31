// Self-check for Rewind helpers (`rewind.ts`).
// Run with: node --experimental-strip-types ui/src/lib/rewind.check.ts
import { REWIND_DISMISSED_KEY, shouldShowRewindPopup } from './rewind.ts';

function ok(cond: boolean, what: string): void {
	if (!cond) throw new Error(`FAIL: ${what}`);
}

ok(REWIND_DISMISSED_KEY === 'rewind_dismissed_year', 'dismissed key constant matches contract');
ok(!shouldShowRewindPopup(new Date(2026, 10, 30, 23, 59), true, null), 'Nov 30 returns false');
ok(shouldShowRewindPopup(new Date(2026, 11, 1, 0, 0), true, null), 'Dec 1 returns true');
ok(shouldShowRewindPopup(new Date(2026, 11, 31, 23, 59), true, null), 'Dec 31 returns true');
ok(!shouldShowRewindPopup(new Date(2027, 0, 1, 0, 0), true, null), 'Jan 1 returns false');
ok(!shouldShowRewindPopup(new Date(2026, 11, 15, 12, 0), true, '2026'), 'already-dismissed year returns false');
ok(shouldShowRewindPopup(new Date(2026, 11, 15, 12, 0), true, '2025'), 'previous year dismissal still shows current year');
ok(!shouldShowRewindPopup(new Date(2026, 11, 15, 12, 0), false, null), 'no-data returns false');

console.log('ok');
