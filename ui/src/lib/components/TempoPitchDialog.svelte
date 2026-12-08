<script lang="ts">
	import { HugeiconsIcon } from '@hugeicons/svelte';
	import {
		AudioWave02Icon,
		FastForwardIcon,
		MinusSignIcon,
		PlusSignIcon
	} from '@hugeicons/core-free-icons';
	import type { IconSvgElement } from '@hugeicons/svelte';
	import { Button } from '$lib/components/ui/button';
	import * as Dialog from '$lib/components/ui/dialog';
	import { inRoom } from '$lib/lt.svelte';
	import { playback, setAudioFx as applyFx } from '$lib/player.svelte';

	let { open = $bindable(false) }: { open: boolean } = $props();

	const SPEEDS = Array.from({ length: 36 }, (_, i) => Math.round((0.25 + i * 0.05) * 100) / 100);
	const SEMITONES = { min: -12, max: 12 };

	const PRESETS = [
		{ label: 'Original', speed: 1.0, semitones: 0, reverb: 0, vocalReduction: 0 },
		{ label: 'Slowed + Reverb', speed: 0.85, semitones: -1, reverb: 0.55, vocalReduction: 0 },
		{ label: 'Sped Up', speed: 1.25, semitones: 4, reverb: 0, vocalReduction: 0 },
		{ label: 'Deep Slowed', speed: 0.8, semitones: -3, reverb: 0.65, vocalReduction: 0 },
		{ label: 'Nightcore', speed: 1.25, semitones: 3, reverb: 0, vocalReduction: 0 },
		{ label: 'Karaoke', speed: 1.0, semitones: 0, reverb: 0.15, vocalReduction: 0.9 }
	];

	let speedIndex = $derived(Math.max(0, SPEEDS.indexOf(playback.speed)));
</script>

{#snippet stepper(
	icon: IconSvgElement,
	label: string,
	value: string,
	onStep: (dir: number) => void,
	atMin: boolean,
	atMax: boolean
)}
	<div class="flex items-center gap-4">
		<HugeiconsIcon {icon} class="h-5 w-5 shrink-0 text-muted-foreground" />
		<span class="flex-1 text-sm">{label}</span>
		<Button
			variant="ghost"
			size="icon-sm"
			disabled={atMin}
			onclick={() => onStep(-1)}
			aria-label="Decrease {label}"
		>
			<HugeiconsIcon icon={MinusSignIcon} class="h-4 w-4" />
		</Button>
		<span class="w-16 text-center font-medium tabular-nums">{value}</span>
		<Button
			variant="ghost"
			size="icon-sm"
			disabled={atMax}
			onclick={() => onStep(1)}
			aria-label="Increase {label}"
		>
			<HugeiconsIcon icon={PlusSignIcon} class="h-4 w-4" />
		</Button>
	</div>
{/snippet}

<Dialog.Root bind:open>
	<Dialog.Content class="gap-5 sm:max-w-md">
		<div class="grid gap-1">
			<Dialog.Title class="text-lg font-semibold">Audio Effects</Dialog.Title>
			<Dialog.Description class="text-xs text-muted-foreground">
				Tempo, pitch, room reverb, and karaoke vocal remover. Syncs to your connected Play Anywhere
				device when mirroring playback.
			</Dialog.Description>
		</div>

		<!-- Square FX Presets -->
		<div class="flex flex-wrap gap-1.5">
			{#each PRESETS as preset (preset.label)}
				{@const active =
					Math.abs(playback.speed - preset.speed) < 0.02 &&
					playback.semitones === preset.semitones &&
					Math.abs(playback.reverb - preset.reverb) < 0.04 &&
					Math.abs(playback.vocalReduction - preset.vocalReduction) < 0.04}
				<button
					type="button"
					onclick={() =>
						applyFx(
							inRoom() ? playback.speed : preset.speed,
							preset.semitones,
							preset.reverb,
							preset.vocalReduction
						)}
					class="rounded-full border px-3 py-1 text-xs font-medium transition-colors cursor-pointer {active
						? 'border-primary bg-primary text-primary-foreground'
						: 'border-border/70 bg-muted/40 text-foreground hover:bg-muted'}"
				>
					{preset.label}
				</button>
			{/each}
		</div>

		<div class="flex flex-col gap-4">
			{#if !inRoom()}
				{@render stepper(
					FastForwardIcon,
					'Tempo',
					`${playback.speed.toFixed(2)}x`,
					(d) =>
						applyFx(
							SPEEDS[speedIndex + d],
							playback.semitones,
							playback.reverb,
							playback.vocalReduction
						),
					speedIndex === 0,
					speedIndex === SPEEDS.length - 1
				)}
			{/if}
			{@render stepper(
				AudioWave02Icon,
				'Pitch',
				playback.semitones > 0 ? `+${playback.semitones}` : String(playback.semitones),
				(d) =>
					applyFx(
						playback.speed,
						playback.semitones + d,
						playback.reverb,
						playback.vocalReduction
					),
				playback.semitones === SEMITONES.min,
				playback.semitones === SEMITONES.max
			)}

			<!-- Room Reverb Slider -->
			<div class="space-y-1.5">
				<div class="flex items-center justify-between text-sm">
					<span class="text-foreground">Reverb</span>
					<span class="text-xs font-medium tabular-nums text-muted-foreground">
						{playback.reverb <= 0.005 ? 'Off' : `${Math.round(playback.reverb * 100)}%`}
					</span>
				</div>
				<input
					type="range"
					min="0"
					max="1"
					step="0.05"
					value={playback.reverb}
					oninput={(e) =>
						applyFx(
							playback.speed,
							playback.semitones,
							parseFloat(e.currentTarget.value),
							playback.vocalReduction
						)}
					class="w-full accent-primary cursor-pointer"
				/>
			</div>

			<!-- Vocal Remover (Karaoke) Slider -->
			<div class="space-y-1.5">
				<div class="flex items-center justify-between text-sm">
					<span class="text-foreground">Vocal Remover (Karaoke)</span>
					<span class="text-xs font-medium tabular-nums text-muted-foreground">
						{playback.vocalReduction <= 0.005
							? 'Off'
							: `${Math.round(playback.vocalReduction * 100)}%`}
					</span>
				</div>
				<input
					type="range"
					min="0"
					max="1"
					step="0.05"
					value={playback.vocalReduction}
					oninput={(e) =>
						applyFx(
							playback.speed,
							playback.semitones,
							playback.reverb,
							parseFloat(e.currentTarget.value)
						)}
					class="w-full accent-primary cursor-pointer"
				/>
			</div>
		</div>

		<div class="flex justify-end gap-2">
			<Button variant="outline" size="sm" onclick={() => applyFx(1, 0, 0, 0)}>Reset</Button>
			<Button size="sm" onclick={() => (open = false)}>Done</Button>
		</div>
	</Dialog.Content>
</Dialog.Root>
