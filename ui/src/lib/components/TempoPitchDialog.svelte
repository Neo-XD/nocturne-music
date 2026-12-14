<script lang="ts">
	// Non-modal Audio FX panel anchored above the player bar so transport/seek stay usable while tuning.
	import { untrack } from 'svelte';
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/svelte';
	import {
		ArrowTurnBackwardIcon,
		AudioWave02Icon,
		BookmarkAdd02Icon,
		Cancel01Icon,
		FastForwardIcon,
		MinusSignIcon,
		PlusSignIcon
	} from '@hugeicons/core-free-icons';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { inRoom } from '$lib/lt.svelte';
	import { playback, setAudioFx as applyFx } from '$lib/player.svelte';

	let { open = $bindable(false) }: { open: boolean } = $props();

	interface FxPreset {
		id: string;
		label: string;
		speed: number;
		semitones: number;
		reverb: number;
		vocalReduction: number;
		custom?: boolean;
	}

	const STORAGE_KEY = 'nocturne_audio_fx_presets';
	const SPEEDS = Array.from({ length: 36 }, (_, i) => Math.round((0.25 + i * 0.05) * 100) / 100);
	const SEMITONES = { min: -12, max: 12 };

	const BUILTIN_PRESETS: FxPreset[] = [
		{ id: 'original', label: 'Original', speed: 1.0, semitones: 0, reverb: 0, vocalReduction: 0 },
		{ id: 'slowed-reverb', label: 'Slowed + Reverb', speed: 0.85, semitones: -1, reverb: 0.55, vocalReduction: 0 },
		{ id: 'sped-up', label: 'Sped Up', speed: 1.25, semitones: 4, reverb: 0, vocalReduction: 0 },
		{ id: 'deep-slowed', label: 'Deep Slowed', speed: 0.8, semitones: -3, reverb: 0.65, vocalReduction: 0 },
		{ id: 'nightcore', label: 'Nightcore', speed: 1.25, semitones: 3, reverb: 0, vocalReduction: 0 },
		{ id: 'daycore', label: 'Daycore', speed: 0.85, semitones: -2, reverb: 0.35, vocalReduction: 0 },
		{ id: 'karaoke', label: 'DSP Vocal Cut', speed: 1.0, semitones: 0, reverb: 0.15, vocalReduction: 0.9 }
	];

	function loadCustomPresets(): FxPreset[] {
		try {
			const raw = localStorage.getItem(STORAGE_KEY);
			if (!raw) return [];
			const parsed = JSON.parse(raw);
			return Array.isArray(parsed) ? parsed : [];
		} catch {
			return [];
		}
	}

	let customPresets = $state<FxPreset[]>(typeof localStorage !== 'undefined' ? loadCustomPresets() : []);
	let naming = $state(false);
	let presetName = $state('');
	let panelEl = $state<HTMLElement | null>(null);
	let barGap = $state(88);

	const allPresets = $derived([...BUILTIN_PRESETS, ...customPresets]);
	const speedIndex = $derived(Math.max(0, SPEEDS.findIndex((s) => Math.abs(s - playback.speed) < 0.01)));
	const isModified = $derived(
		Math.abs(playback.speed - 1) > 0.01 ||
			playback.semitones !== 0 ||
			playback.reverb > 0.005 ||
			playback.vocalReduction > 0.005
	);

	function saveCurrentPreset() {
		const name = presetName.trim().slice(0, 28);
		if (!name) return;
		const next: FxPreset = {
			id: `custom-${Date.now()}`,
			label: name,
			speed: playback.speed,
			semitones: playback.semitones,
			reverb: playback.reverb,
			vocalReduction: playback.vocalReduction,
			custom: true
		};
		customPresets = [...customPresets, next];
		try {
			localStorage.setItem(STORAGE_KEY, JSON.stringify(customPresets));
		} catch {}
		presetName = '';
		naming = false;
	}

	function deleteCustomPreset(id: string) {
		customPresets = customPresets.filter((p) => p.id !== id);
		try {
			localStorage.setItem(STORAGE_KEY, JSON.stringify(customPresets));
		} catch {}
	}

	$effect(() => {
		if (!open) {
			naming = false;
			return;
		}
		const onDown = (e: PointerEvent) => {
			const target = e.target instanceof Element ? e.target : null;
			if (!target || panelEl?.contains(target) || target.closest('[data-player-bar]')) return;
			open = false;
		};
		const onKey = (e: KeyboardEvent) => {
			if (e.key === 'Escape') {
				e.stopPropagation();
				open = false;
			}
		};
		document.addEventListener('pointerdown', onDown, true);
		document.addEventListener('keydown', onKey, true);
		return () => {
			document.removeEventListener('pointerdown', onDown, true);
			document.removeEventListener('keydown', onKey, true);
		};
	});

	$effect(() => {
		if (!open) return;
		void playback.now;
		const measure = () => {
			const bar = document.querySelector<HTMLElement>('[data-player-bar]');
			if (!bar) {
				barGap = 88;
				return;
			}
			const rect = bar.getBoundingClientRect();
			barGap = Math.max(72, Math.round(window.innerHeight - rect.top + 10));
		};
		measure();
		const observer = new ResizeObserver(measure);
		const bar = document.querySelector<HTMLElement>('[data-player-bar]');
		if (bar) observer.observe(bar);
		window.addEventListener('resize', measure);
		return () => {
			observer.disconnect();
			window.removeEventListener('resize', measure);
		};
	});
</script>

{#snippet stepper(
	icon: IconSvgElement,
	label: string,
	value: string,
	onStep: (dir: number) => void,
	atMin: boolean,
	atMax: boolean
)}
	<div class="flex items-center gap-3">
		<HugeiconsIcon {icon} class="h-4 w-4 shrink-0 text-muted-foreground" />
		<span class="flex-1 text-xs font-medium text-foreground">{label}</span>
		<Button
			variant="ghost"
			size="icon-sm"
			disabled={atMin}
			onclick={() => onStep(-1)}
			aria-label="Decrease {label}"
			class="h-7 w-7 cursor-pointer"
		>
			<HugeiconsIcon icon={MinusSignIcon} class="h-3.5 w-3.5" />
		</Button>
		<span class="w-14 text-center text-xs font-semibold tabular-nums">{value}</span>
		<Button
			variant="ghost"
			size="icon-sm"
			disabled={atMax}
			onclick={() => onStep(1)}
			aria-label="Increase {label}"
			class="h-7 w-7 cursor-pointer"
		>
			<HugeiconsIcon icon={PlusSignIcon} class="h-3.5 w-3.5" />
		</Button>
	</div>
{/snippet}

{#if open}
	<div
		bind:this={panelEl}
		role="dialog"
		aria-label="Audio Effects"
		tabindex="-1"
		in:fly={{ y: 12, duration: 180, easing: cubicOut }}
		out:fly={{ y: 10, duration: 130, easing: cubicOut }}
		style="bottom: {barGap}px;"
		class="fixed right-4 z-[60] w-[min(24rem,calc(100vw-2rem))] rounded-2xl border border-border/70 bg-popover/95 p-4 text-popover-foreground shadow-2xl backdrop-blur-2xl outline-none"
	>
		<!-- Header -->
		<div class="mb-3 flex items-center justify-between gap-2">
			<div class="flex items-center gap-2">
				<HugeiconsIcon icon={AudioWave02Icon} class="h-4 w-4 text-primary" />
				<h3 class="text-sm font-semibold">Audio Effects</h3>
			</div>
			<div class="flex items-center gap-1">
				{#if isModified}
					<Button
						variant="ghost"
						size="icon-sm"
						onclick={() => (naming = !naming)}
						title="Save as preset"
						aria-label="Save as preset"
						class="h-7 w-7 cursor-pointer"
					>
						<HugeiconsIcon icon={BookmarkAdd02Icon} class="h-3.5 w-3.5" />
					</Button>
					<Button
						variant="ghost"
						size="icon-sm"
						onclick={() => applyFx(1, 0, 0, 0)}
						title="Reset effects"
						aria-label="Reset effects"
						class="h-7 w-7 cursor-pointer"
					>
						<HugeiconsIcon icon={ArrowTurnBackwardIcon} class="h-3.5 w-3.5" />
					</Button>
				{/if}
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => (open = false)}
					aria-label="Close"
					class="h-7 w-7 cursor-pointer"
				>
					<HugeiconsIcon icon={Cancel01Icon} class="h-3.5 w-3.5" />
				</Button>
			</div>
		</div>

		{#if naming}
			<form
				onsubmit={(e) => {
					e.preventDefault();
					saveCurrentPreset();
				}}
				class="mb-3 flex items-center gap-1.5"
			>
				<Input
					bind:value={presetName}
					placeholder="Preset name..."
					maxlength={28}
					class="h-8 flex-1 text-xs"
				/>
				<Button type="submit" size="sm" class="h-8 px-3 text-xs cursor-pointer">Save</Button>
			</form>
		{/if}

		<!-- Presets -->
		<div class="mb-4 flex flex-wrap gap-1.5">
			{#each allPresets as preset (preset.id)}
				{@const active =
					Math.abs(playback.speed - preset.speed) < 0.02 &&
					playback.semitones === preset.semitones &&
					Math.abs(playback.reverb - preset.reverb) < 0.04 &&
					Math.abs(playback.vocalReduction - preset.vocalReduction) < 0.04}
				<div class="group/preset relative inline-flex items-center">
					<button
						type="button"
						onclick={() =>
							applyFx(
								inRoom() ? playback.speed : preset.speed,
								preset.semitones,
								preset.reverb,
								preset.vocalReduction
							)}
						class="rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer {preset.custom ? 'pr-6' : ''} {active
							? 'border-primary bg-primary text-primary-foreground'
							: 'border-border/70 bg-muted/40 text-foreground hover:bg-muted'}"
					>
						{preset.label}
					</button>
					{#if preset.custom}
						<button
							type="button"
							onclick={() => deleteCustomPreset(preset.id)}
							aria-label="Delete {preset.label}"
							class="absolute right-1.5 flex h-4 w-4 items-center justify-center rounded-full opacity-60 transition-opacity hover:opacity-100 cursor-pointer {active ? 'text-primary-foreground' : 'text-muted-foreground'}"
						>
							<HugeiconsIcon icon={Cancel01Icon} class="h-2.5 w-2.5" />
						</button>
					{/if}
				</div>
			{/each}
		</div>

		<!-- Sliders & Steppers -->
		<div class="flex flex-col gap-3.5 border-t border-border/50 pt-3.5">
			{#if !inRoom()}
				{@render stepper(
					FastForwardIcon,
					'Tempo',
					`${playback.speed.toFixed(2)}x`,
					(d) =>
						applyFx(
							SPEEDS[Math.min(SPEEDS.length - 1, Math.max(0, speedIndex + d))],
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
			<div class="space-y-1">
				<div class="flex items-center justify-between text-xs">
					<span class="font-medium text-foreground">Reverb</span>
					<span class="font-medium tabular-nums text-muted-foreground">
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

			<!-- Quick DSP Vocal Cut Slider -->
			<div class="space-y-1">
				<div class="flex items-center justify-between text-xs">
					<span class="font-medium text-foreground">Quick Vocal Cut (DSP)</span>
					<span class="font-medium tabular-nums text-muted-foreground">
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
	</div>
{/if}
