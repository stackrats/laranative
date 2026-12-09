import { usePage } from '@inertiajs/vue3';
import { computed } from 'vue';

/** What every page gets: the flashed status line, and whether it's in the app. */
export interface Shared {
    [key: string]: unknown;
    name: string;
    status: string | null;
    inApp: boolean;
}

export const useShared = () => {
    const page = usePage<Shared>();
    return {
        status: computed(() => page.props.status),
        inApp: computed(() => page.props.inApp),
    };
};

export type Kind = 'scan' | 'photo' | 'answer' | 'voice';

export interface Result {
    id: number;
    team: string;
    found: number;
    points: number;
    seconds: number;
}

/** A quest as phones download it, and join pages show it. */
export interface Download {
    code: string;
    title: string;
    intro: string;
    minutes: number | null;
    checkpoints: { title: string; kind: Kind; points: number }[];
}

export const kinds: Record<Kind, { label: string; colour: string }> = {
    scan: { label: 'Scan the code', colour: 'bg-sky/15 text-sky-700' },
    photo: { label: 'Take a photo', colour: 'bg-coral/15 text-rose-700' },
    answer: { label: 'Solve the riddle', colour: 'bg-sun/25 text-amber-800' },
    voice: { label: 'Say it out loud', colour: 'bg-mint/15 text-emerald-700' },
};

/** `seconds` as a clock shows them: `12:04`, or `1:02:03`. */
export const duration = (seconds: number) => {
    const total = Math.max(0, Math.floor(seconds));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor(total / 60) % 60;
    const rest = String(total % 60).padStart(2, '0');
    return hours > 0 ? `${hours}:${String(minutes).padStart(2, '0')}:${rest}` : `${minutes}:${rest}`;
};
