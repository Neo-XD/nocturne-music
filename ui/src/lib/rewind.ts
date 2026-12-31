export const REWIND_DISMISSED_KEY = 'rewind_dismissed_year';

export function shouldShowRewindPopup(
	now: Date,
	hasData: boolean,
	dismissedYear: string | null | undefined
): boolean {
	if (!hasData) return false;
	if (now.getMonth() !== 11 || now.getDate() < 1) return false;
	return dismissedYear !== String(now.getFullYear());
}

export function getPeakTimeOfDay(
	hourlyPlays: number[],
	recentPlays: Array<{ playedAt: number }> = []
): { label: string; peakHour: number; buckets: { night: number; morning: number; afternoon: number; evening: number } } {
	const hours = Array(24).fill(0);
	if (recentPlays.length > 0) {
		for (const item of recentPlays) {
			const h = new Date(item.playedAt * 1000).getHours();
			if (h >= 0 && h < 24) hours[h] += 1;
		}
	} else {
		for (let h = 0; h < 24; h++) {
			hours[h] = hourlyPlays[h] ?? 0;
		}
	}

	let peakHour = 0;
	let peakCount = -1;
	let night = 0;
	let morning = 0;
	let afternoon = 0;
	let evening = 0;
	for (let h = 0; h < 24; h++) {
		const c = hours[h] ?? 0;
		if (c > peakCount) {
			peakCount = c;
			peakHour = h;
		}
		if (h < 6) night += c;
		else if (h < 12) morning += c;
		else if (h < 18) afternoon += c;
		else evening += c;
	}

	let label = 'Evening';
	let best = evening;
	if (night > best) {
		label = 'Late Night';
		best = night;
	}
	if (morning > best) {
		label = 'Morning';
		best = morning;
	}
	if (afternoon > best) {
		label = 'Afternoon';
	}

	return { label, peakHour, buckets: { night, morning, afternoon, evening } };
}
