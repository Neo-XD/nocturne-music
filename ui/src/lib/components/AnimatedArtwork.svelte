<script lang="ts">
	import { onMount } from 'svelte';
	import { playback, prefs } from '$lib/player.svelte';
	import { fetchImageDataUrl } from '$lib/api';
	import { beatState, retainVisualizer } from '$lib/visualizer.svelte';

	let {
		src,
		alt = '',
		class: className = '',
		style = '',
		intensity = 1.0,
		speed = 1.0,
		blur = 24
	}: {
		src?: string | null;
		alt?: string;
		class?: string;
		style?: string;
		intensity?: number;
		speed?: number;
		blur?: number;
	} = $props();

	let canvasEl: HTMLCanvasElement | undefined = $state();
	let gl: WebGLRenderingContext | null = null;
	let program: WebGLProgram | null = null;
	let uniformLocs: {
		u_time: WebGLUniformLocation | null;
		u_speed: WebGLUniformLocation | null;
		u_intensity: WebGLUniformLocation | null;
		u_mix: WebGLUniformLocation | null;
		u_has_image: WebGLUniformLocation | null;
		u_image: WebGLUniformLocation | null;
		u_next_image: WebGLUniformLocation | null;
	} | null = null;
	let canvasWidth = 0;
	let canvasHeight = 0;
	let needsResize = false;
	let currentTexture: WebGLTexture | null = null;
	let nextTexture: WebGLTexture | null = null;
	let dummyTexture: WebGLTexture | null = null;
	let lastLoadedSource: HTMLImageElement | ImageBitmap | null = null;
	let lastBakedBlur = -1;
	let blurDebounce: ReturnType<typeof setTimeout> | undefined;
	let textureMix = 1.0;
	let currentSrc = '';
	let animId = 0;
	let startTime = performance.now();
	let pausedAt = 0;
	let totalPausedDuration = 0;
	let accumulatedTime = 0;
	let lastFrameTime = performance.now();
	let smoothBeat = 0;
	let smoothBass = 0;
	let isVisible = $state(true);
	let docHidden = $state(typeof document !== 'undefined' ? document.hidden : false);
	let webglFailed = $state(false);
	let textureReady = $state(false);

	// Only run WASAPI loopback while this canvas is visible, playing, and beat-reactive is enabled.
	$effect(() => {
		const active = prefs.beatReactiveBg && !playback.paused && isVisible && !docHidden && !webglFailed;
		if (!active) return;
		return retainVisualizer();
	});

	const VS_SOURCE = `
		attribute vec2 a_position;
		varying vec2 v_uv;
		void main() {
			v_uv = (a_position + 1.0) * 0.5;
			v_uv.y = 1.0 - v_uv.y;
			gl_Position = vec4(a_position, 0.0, 1.0);
		}
	`;

	const FS_SOURCE = `
		precision highp float;
		varying vec2 v_uv;
		uniform sampler2D u_image;
		uniform sampler2D u_next_image;
		uniform float u_mix;
		uniform float u_time;
		uniform float u_speed;
		uniform float u_intensity;
		uniform float u_has_image;

		// 2D Simplex Noise for organic fluid domain warping
		vec3 mod289(vec3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
		vec2 mod289(vec2 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
		vec3 permute(vec3 x) { return mod289(((x * 34.0) + 1.0) * x); }

		float snoise(vec2 v) {
			const vec4 C = vec4(0.211324865405187, 0.366025403784439, -0.577350269189626, 0.024390243902439);
			vec2 i  = floor(v + dot(v, C.yy));
			vec2 x0 = v - i + dot(i, C.xx);
			vec2 i1 = (x0.x > x0.y) ? vec2(1.0, 0.0) : vec2(0.0, 1.0);
			vec4 x12 = x0.xyxy + C.xxzz;
			x12.xy -= i1;
			i = mod289(i);
			vec3 p = permute(permute(i.y + vec3(0.0, i1.y, 1.0)) + i.x + vec3(0.0, i1.x, 1.0));
			vec3 m = max(0.5 - vec3(dot(x0, x0), dot(x12.xy, x12.xy), dot(x12.zw, x12.zw)), 0.0);
			m = m * m;
			m = m * m;
			vec3 x = 2.0 * fract(p * C.www) - 1.0;
			vec3 h = abs(x) - 0.5;
			vec3 ox = floor(x + 0.5);
			vec3 a0 = x - ox;
			m *= 1.79284291400159 - 0.85373472095314 * (a0 * a0 + h * h);
			vec3 g;
			g.x  = a0.x  * x0.x  + h.x  * x0.y;
			g.yz = a0.yz * x12.xz + h.yz * x12.yw;
			return 130.0 * dot(m, g);
		}

		// Mirrored UV repeat prevents flat edge-clamping streaks at high warp intensities.
		vec2 mirrorUv(vec2 uv) {
			vec2 m = mod(uv, 2.0);
			return mix(m, 2.0 - m, step(1.0, m));
		}

		vec3 sampleArtwork(vec2 uv) {
			vec2 u = clamp(mirrorUv(uv), 0.004, 0.996);
			vec3 c = texture2D(u_image, u).rgb;
			if (u_mix < 1.0) {
				c = mix(c, texture2D(u_next_image, u).rgb, u_mix);
			}
			return c;
		}

		void main() {
			vec2 uv = v_uv;
			float t = u_time * u_speed * 0.12;

			// True 2-stage Kawarp domain warping: stage 1 (q) feeds into stage 2 (r).
			vec2 q = vec2(
				snoise(uv * 1.15 + vec2(t * 0.7, t * 0.45)),
				snoise(uv * 1.15 + vec2(-t * 0.55, t * 0.65) + vec2(5.2, 1.3))
			);
			vec2 r = vec2(
				snoise(uv * 1.65 + q * (0.65 * max(u_intensity, 0.25)) + vec2(t * 0.4, -t * 0.5) + vec2(1.7, 9.2)),
				snoise(uv * 1.65 + q * (0.65 * max(u_intensity, 0.25)) + vec2(-t * 0.45, t * 0.35) + vec2(8.3, 2.8))
			);

			vec2 warp = (q * 0.45 + r * 0.55) * (u_intensity * 0.34);
			vec2 warpedUv = uv + warp;

			vec3 col;

			if (u_has_image < 0.5) {
				vec3 c1 = vec3(0.32, 0.55, 0.96);
				vec3 c2 = vec3(0.86, 0.32, 0.65);
				vec3 c3 = vec3(0.18, 0.78, 0.72);
				vec3 c4 = vec3(0.10, 0.12, 0.22);

				float m1 = snoise(warpedUv * 0.4 + vec2(t * 0.4, -t * 0.3)) * 0.5 + 0.5;
				float m2 = snoise(warpedUv * 0.7 - vec2(-t * 0.3, t * 0.4)) * 0.5 + 0.5;
				float m3 = snoise(warpedUv * 1.0 + vec2(t * 0.3, t * 0.2)) * 0.5 + 0.5;

				col = mix(c1, c2, m1);
				col = mix(col, c3, m2 * 0.75);
				col = mix(col, c4, (1.0 - m3) * 0.45);
			} else {
				// Tight 5-tap smooth sample; main Gaussian blur is pre-baked once on texture upload (0% per-frame GPU cost).
				float o = 0.012 + u_intensity * 0.006;
				col = sampleArtwork(warpedUv) * 0.36;
				col += sampleArtwork(warpedUv + vec2(o, o)) * 0.16;
				col += sampleArtwork(warpedUv + vec2(-o, o)) * 0.16;
				col += sampleArtwork(warpedUv + vec2(o, -o)) * 0.16;
				col += sampleArtwork(warpedUv + vec2(-o, -o)) * 0.16;

				// Subtle contrast & vibrance lift so album hues stay rich instead of washed out.
				float luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
				col = mix(vec3(luma), col, 1.32);
				col = clamp((col - 0.5) * 1.18 + 0.5, 0.0, 1.0);
			}

			gl_FragColor = vec4(col, 1.0);
		}
	`;

	function createShader(gl: WebGLRenderingContext, type: number, source: string): WebGLShader | null {
		const shader = gl.createShader(type);
		if (!shader) return null;
		gl.shaderSource(shader, source);
		gl.compileShader(shader);
		if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
			console.error('Shader compile error:', gl.getShaderInfoLog(shader));
			gl.deleteShader(shader);
			return null;
		}
		return shader;
	}

	function initGL(canvas: HTMLCanvasElement): boolean {
		try {
			gl = canvas.getContext('webgl', { alpha: false, antialias: false, powerPreference: 'low-power' });
			if (!gl) return false;

			const vs = createShader(gl, gl.VERTEX_SHADER, VS_SOURCE);
			const fs = createShader(gl, gl.FRAGMENT_SHADER, FS_SOURCE);
			if (!vs || !fs) return false;

			program = gl.createProgram();
			if (!program) return false;
			gl.attachShader(program, vs);
			gl.attachShader(program, fs);
			gl.linkProgram(program);

			if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
				console.error('Program link error:', gl.getProgramInfoLog(program));
				return false;
			}

			gl.useProgram(program);

			const posBuf = gl.createBuffer();
			gl.bindBuffer(gl.ARRAY_BUFFER, posBuf);
			gl.bufferData(
				gl.ARRAY_BUFFER,
				new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
				gl.STATIC_DRAW
			);

			const posLoc = gl.getAttribLocation(program, 'a_position');
			gl.enableVertexAttribArray(posLoc);
			gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0);

			dummyTexture = createDummyTexture(gl);
			uniformLocs = {
				u_time: gl.getUniformLocation(program, 'u_time'),
				u_speed: gl.getUniformLocation(program, 'u_speed'),
				u_intensity: gl.getUniformLocation(program, 'u_intensity'),
				u_mix: gl.getUniformLocation(program, 'u_mix'),
				u_has_image: gl.getUniformLocation(program, 'u_has_image'),
				u_image: gl.getUniformLocation(program, 'u_image'),
				u_next_image: gl.getUniformLocation(program, 'u_next_image')
			};
			return true;
		} catch (e) {
			console.error('Failed to init WebGL:', e);
			return false;
		}
	}

	function createDummyTexture(gl: WebGLRenderingContext): WebGLTexture | null {
		const tex = gl.createTexture();
		if (!tex) return null;
		gl.bindTexture(gl.TEXTURE_2D, tex);
		gl.texImage2D(
			gl.TEXTURE_2D,
			0,
			gl.RGBA,
			1,
			1,
			0,
			gl.RGBA,
			gl.UNSIGNED_BYTE,
			new Uint8Array([0, 0, 0, 0])
		);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
		return tex;
	}

	function downscaleImg(source: HTMLImageElement | ImageBitmap, blurPx = blur): TexImageSource {
		const maxDim = 256;
		const srcW = source instanceof HTMLImageElement ? source.naturalWidth || maxDim : source.width || maxDim;
		const srcH = source instanceof HTMLImageElement ? source.naturalHeight || maxDim : source.height || maxDim;
		const scale = Math.min(1, maxDim / Math.max(srcW, srcH));
		const w = Math.max(32, Math.round(srcW * scale));
		const h = Math.max(32, Math.round(srcH * scale));
		const c = document.createElement('canvas');
		c.width = w;
		c.height = h;
		const ctx = c.getContext('2d');
		if (ctx) {
			// Pre-bake a smooth Gaussian blur scaled to the 256px texture (0% per-frame GPU cost).
			const scaledBlur = Math.max(0, blurPx * 0.45);
			ctx.filter = scaledBlur > 0.5 ? `blur(${scaledBlur.toFixed(1)}px)` : 'none';
			// Overscan proportionally so blurred edges never fade to transparent black.
			const pad = scaledBlur > 0.5 ? Math.round(Math.min(w * 0.35, scaledBlur * 2.2)) : 0;
			ctx.drawImage(source, -pad, -pad, w + pad * 2, h + pad * 2);
			return c;
		}
		return source;
	}

	function setLoadedSource(source: HTMLImageElement | ImageBitmap) {
		if (lastLoadedSource && lastLoadedSource !== source && 'close' in lastLoadedSource) {
			try {
				lastLoadedSource.close();
			} catch {}
		}
		lastLoadedSource = source;
		lastBakedBlur = blur;
	}

	function rebakeCurrentBlur(blurPx: number) {
		if (!gl || !lastLoadedSource) return;
		const tex = uploadTex(gl, downscaleImg(lastLoadedSource, blurPx));
		if (!tex) return;
		if (currentTexture) gl.deleteTexture(currentTexture);
		currentTexture = tex;
		if (nextTexture) {
			gl.deleteTexture(nextTexture);
			nextTexture = null;
		}
		textureMix = 1.0;
		lastBakedBlur = blurPx;
		scheduleRender();
	}

	function uploadTex(gl: WebGLRenderingContext, source: TexImageSource): WebGLTexture | null {
		const tex = gl.createTexture();
		if (!tex) return null;
		gl.bindTexture(gl.TEXTURE_2D, tex);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
		gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
		gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
		return tex;
	}

	async function updateImage(newSrc: string) {
		if (!gl || !program || !newSrc) return;
		currentSrc = newSrc;
		const reqSrc = newSrc;

		try {
			let newTex: WebGLTexture | null = null;
			let resolvedSrc = newSrc;

			if (/^https?:\/\//i.test(newSrc) && !newSrc.includes('asset.localhost')) {
				try {
					resolvedSrc = await fetchImageDataUrl(newSrc);
				} catch {}
			}

			if (resolvedSrc.startsWith('data:')) {
				const img = new Image();
				await new Promise((resolve, reject) => {
					img.onload = resolve;
					img.onerror = reject;
					img.src = resolvedSrc;
				});
				if (!gl || !program || currentSrc !== reqSrc) return;
				setLoadedSource(img);
				newTex = uploadTex(gl, downscaleImg(img, blur));
			} else {
				let fetchUrl = newSrc;
				try {
					const res = await fetch(fetchUrl);
					if (res.ok) {
						const blob = await res.blob();
						if (typeof createImageBitmap === 'function') {
							const bitmap = await createImageBitmap(blob, {
								resizeWidth: 256,
								resizeHeight: 256,
								resizeQuality: 'medium'
							});
							if (!gl || !program || currentSrc !== reqSrc) {
								bitmap.close();
								return;
							}
							setLoadedSource(bitmap);
							newTex = uploadTex(gl, downscaleImg(bitmap, blur));
						} else {
							const blobUrl = URL.createObjectURL(blob);
							const img = new Image();
							await new Promise((resolve, reject) => {
								img.onload = resolve;
								img.onerror = reject;
								img.src = blobUrl;
							});
							URL.revokeObjectURL(blobUrl);
							if (!gl || !program || currentSrc !== reqSrc) return;
							setLoadedSource(img);
							newTex = uploadTex(gl, downscaleImg(img, blur));
						}
					}
				} catch {}

				if (!newTex) {
					const img = new Image();
					if (/^https?:\/\//i.test(newSrc) && !newSrc.includes('asset.localhost')) {
						img.crossOrigin = 'anonymous';
					}
					await new Promise((resolve, reject) => {
						img.onload = resolve;
						img.onerror = reject;
						img.src = newSrc;
					});
					if (!gl || !program || currentSrc !== reqSrc) return;
					setLoadedSource(img);
					newTex = uploadTex(gl, downscaleImg(img, blur));
				}
			}

			if (newTex) {
				if (!currentTexture) {
					currentTexture = newTex;
					textureMix = 1.0;
				} else {
					if (nextTexture) gl.deleteTexture(nextTexture);
					nextTexture = newTex;
					textureMix = 0.0;
				}
				textureReady = true;
				scheduleRender();
			}
		} catch (err) {
			console.warn('AnimatedArtwork texture loading warning:', err);
		}
	}

	const FRAME_INTERVAL_MS = 1000 / 30;
	let lastDrawAt = 0;

	function scheduleRender() {
		if (animId || !isVisible || (typeof document !== 'undefined' && document.hidden)) return;
		animId = requestAnimationFrame(render);
	}

	function render(frameTs: number) {
		animId = 0;
		if (!gl || !program || !uniformLocs || !canvasEl || !isVisible) return;

		// Cap to ~30fps so Chromium doesn't re-composite backdrop-blur layers 60 times/sec.
		const animating = !playback.paused || textureMix < 1.0;
		if (animating && lastDrawAt > 0 && frameTs - lastDrawAt < FRAME_INTERVAL_MS - 2) {
			scheduleRender();
			return;
		}
		lastDrawAt = frameTs;

		if (needsResize) {
			canvasEl.width = canvasWidth;
			canvasEl.height = canvasHeight;
			gl.viewport(0, 0, canvasWidth, canvasHeight);
			needsResize = false;
		}

		if (textureMix < 1.0) {
			textureMix = Math.min(1.0, textureMix + 0.08);
			if (textureMix >= 1.0) {
				if (currentTexture) gl.deleteTexture(currentTexture);
				currentTexture = nextTexture;
				nextTexture = null;
			}
		}

		const now = performance.now();
		const dt = Math.min((now - lastFrameTime) / 1000, 0.1);
		lastFrameTime = now;

		const stepRate = playback.paused ? 0 : speed;
		if (prefs.beatReactiveBg && !playback.paused && now - beatState.lastAt < 400) {
			const targetBeat = beatState.beat;
			const targetBass = beatState.bass;
			smoothBeat += (targetBeat - smoothBeat) * (targetBeat > smoothBeat ? 0.45 : 0.14);
			smoothBass += (targetBass - smoothBass) * 0.18;
		} else {
			smoothBeat *= 0.88;
			smoothBass *= 0.88;
		}
		const beatBoost =
			prefs.beatReactiveBg && !playback.paused
				? 1.0 + smoothBeat * 1.65 + smoothBass * 0.45
				: 1.0;
		accumulatedTime += dt * stepRate * beatBoost;

		gl.uniform1f(uniformLocs.u_time, accumulatedTime);
		gl.uniform1f(uniformLocs.u_speed, 1.0);
		gl.uniform1f(uniformLocs.u_intensity, intensity);
		gl.uniform1f(uniformLocs.u_mix, textureMix);
		const hasImage = currentTexture ? 1.0 : 0.0;
		gl.uniform1f(uniformLocs.u_has_image, hasImage);

		const activeTex = currentTexture ?? dummyTexture;
		const secondTex = nextTexture ?? dummyTexture;

		if (activeTex) {
			gl.activeTexture(gl.TEXTURE0);
			gl.bindTexture(gl.TEXTURE_2D, activeTex);
			gl.uniform1i(uniformLocs.u_image, 0);
		}

		if (secondTex) {
			gl.activeTexture(gl.TEXTURE1);
			gl.bindTexture(gl.TEXTURE_2D, secondTex);
			gl.uniform1i(uniformLocs.u_next_image, 1);
		}

		gl.drawArrays(gl.TRIANGLES, 0, 6);

		// Stop looping when paused once crossfade finishes so idle GPU usage drops to 0%.
		if (isVisible && !document.hidden && (!playback.paused || textureMix < 1.0)) {
			scheduleRender();
		}
	}

	// Resume or pause rAF cleanly with playback state and document visibility.
	$effect(() => {
		const paused = playback.paused;
		if (docHidden || !isVisible) {
			pausedAt = performance.now();
			if (animId) {
				cancelAnimationFrame(animId);
				animId = 0;
			}
			return;
		}
		lastFrameTime = performance.now();
		if (pausedAt > 0) {
			totalPausedDuration += performance.now() - pausedAt;
			pausedAt = 0;
		}
		if (!paused || textureMix < 1.0) {
			scheduleRender();
		}
	});

	// Re-bake the pre-blurred texture when the user adjusts the blur radius slider.
	$effect(() => {
		const targetBlur = blur;
		if (!lastLoadedSource || targetBlur === lastBakedBlur) return;
		clearTimeout(blurDebounce);
		blurDebounce = setTimeout(() => {
			rebakeCurrentBlur(targetBlur);
		}, 50);
		return () => clearTimeout(blurDebounce);
	});

	// React to source image changes
	$effect(() => {
		if (src !== currentSrc) {
			if (src) {
				updateImage(src);
			} else {
				currentSrc = '';
				if (currentTexture && gl) {
					gl.deleteTexture(currentTexture);
					currentTexture = null;
				}
				if (nextTexture && gl) {
					gl.deleteTexture(nextTexture);
					nextTexture = null;
				}
			}
		}
	});

	onMount(() => {
		if (!canvasEl) return;

		const ok = initGL(canvasEl);
		if (!ok) {
			webglFailed = true;
			return;
		}

		const initialRect = canvasEl.getBoundingClientRect();
		const initW = initialRect.width || canvasEl.clientWidth || 300;
		const initH = initialRect.height || canvasEl.clientHeight || 300;
		// Fluid blurred background looks identical at 192px while cutting GPU pixel shading ~7x.
		const maxDim = 192;
		const maxMeasured = Math.max(initW, initH);
		const initialScale = Math.min(1, maxDim / maxMeasured);
		canvasWidth = Math.max(32, Math.floor(initW * initialScale));
		canvasHeight = Math.max(32, Math.floor(initH * initialScale));
		needsResize = true;

		const resizeObs = new ResizeObserver((entries) => {
			const entry = entries[0];
			if (!entry) return;
			const { width, height } = entry.contentRect;
			if (width > 0 && height > 0) {
				const measured = Math.max(width, height);
				const s = Math.min(1, maxDim / measured);
				const newW = Math.max(32, Math.floor(width * s));
				const newH = Math.max(32, Math.floor(height * s));
				if (newW !== canvasWidth || newH !== canvasHeight) {
					canvasWidth = newW;
					canvasHeight = newH;
					needsResize = true;
					scheduleRender();
				}
			}
		});
		resizeObs.observe(canvasEl);

		const obs = new IntersectionObserver((entries) => {
			const entry = entries[0];
			isVisible = entry ? entry.isIntersecting : true;
			if (isVisible && !document.hidden) {
				scheduleRender();
			} else if (animId) {
				cancelAnimationFrame(animId);
				animId = 0;
			}
		});
		obs.observe(canvasEl);

		const onVisibility = () => {
			docHidden = document.hidden;
			if (document.hidden) {
				if (animId) {
					cancelAnimationFrame(animId);
					animId = 0;
				}
			} else if (isVisible) {
				scheduleRender();
			}
		};
		document.addEventListener('visibilitychange', onVisibility);

		const onContextLost = (e: Event) => {
			e.preventDefault();
			webglFailed = true;
			if (animId) {
				cancelAnimationFrame(animId);
				animId = 0;
			}
		};
		canvasEl.addEventListener('webglcontextlost', onContextLost);

		if (src) updateImage(src);
		if (!document.hidden) {
			scheduleRender();
		}

		return () => {
			clearTimeout(blurDebounce);
			if (lastLoadedSource && 'close' in lastLoadedSource) {
				try {
					lastLoadedSource.close();
				} catch {}
			}
			lastLoadedSource = null;
			canvasEl?.removeEventListener('webglcontextlost', onContextLost);
			document.removeEventListener('visibilitychange', onVisibility);
			obs.disconnect();
			resizeObs.disconnect();
			cancelAnimationFrame(animId);
			if (gl) {
				if (currentTexture) gl.deleteTexture(currentTexture);
				if (nextTexture) gl.deleteTexture(nextTexture);
				if (dummyTexture) gl.deleteTexture(dummyTexture);
				if (program) gl.deleteProgram(program);
			}
		};
	});
</script>

{#if webglFailed}
	{#if src}
		<img {src} {alt} class="{className} object-cover" {style} />
	{:else}
		<div class="{className} bg-gradient-to-br from-primary/30 via-accent/20 to-secondary/30" {style}></div>
	{/if}
{:else}
	<div class="{className} overflow-hidden" {style}>
		{#if src && !textureReady}
			<img {src} {alt} class="h-full w-full object-cover" />
		{/if}
		<canvas
			bind:this={canvasEl}
			aria-label={alt}
			class="block h-full w-full object-cover transition-opacity duration-300 {textureReady ? 'opacity-100' : 'opacity-0'}"
		></canvas>
	</div>
{/if}
