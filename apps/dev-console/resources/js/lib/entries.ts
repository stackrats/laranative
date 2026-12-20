// What the dev server records, as its feed sends it (laranative-dev-protocol's `Entry`), and
// what the console makes of it: tabs, problems, and how each kind reads.

import type { ServerState } from './types';

export type Entry = { id: number; at: number } & (
    | {
          kind: 'request';
          method: string;
          path: string;
          status: number;
          duration_us: number;
          inertia: boolean;
          location?: string;
          asset: boolean;
          /** Laravel refused it for its CSRF token: a 403 with `X-CSRF-Error: token-mismatch`. */
          csrf?: boolean;
      }
    | { kind: 'native_call'; function: string; parameters: unknown; duration_us: number; error?: string }
    | { kind: 'native_event'; event: string; payload: unknown }
    | { kind: 'log'; level: string; target: string; message: string }
    | { kind: 'console'; level: string; message: string; source?: string; stack?: string; device: string }
    | { kind: 'phone'; connected: boolean; device: string; ready: boolean }
    | { kind: 'server'; state: ServerState; message: string }
);

export type Kind = Entry['kind'];

export const TABS: { id: string; label: string; holds: (entry: Entry) => boolean }[] = [
    { id: 'all', label: 'All', holds: () => true },
    { id: 'request', label: 'Requests', holds: (entry) => entry.kind === 'request' },
    { id: 'native', label: 'Native', holds: (entry) => entry.kind === 'native_call' || entry.kind === 'native_event' },
    { id: 'console', label: 'Console', holds: (entry) => entry.kind === 'console' },
    { id: 'log', label: 'Logs', holds: (entry) => entry.kind === 'log' || entry.kind === 'server' },
];

export const KIND_LABELS: Record<Kind, string> = {
    request: 'request',
    native_call: 'native',
    native_event: 'event',
    log: 'log',
    console: 'console',
    server: 'build',
    phone: 'phone',
};

export const time = (at: number): string => new Date(at).toLocaleTimeString([], { hour12: false });

export const duration = (micros: number): string => {
    const milliseconds = micros / 1000;
    return milliseconds < 10 ? `${milliseconds.toFixed(1)} ms` : `${Math.round(milliseconds)} ms`;
};

/** A source URL without the dev server's address. */
export const shortSource = (source?: string): string => (source ? source.replace(/^https?:\/\/[^/]+/, '') : '');

/** The colour of a response's status. */
export function statusTone(status: number): string {
    if (status >= 500) return 'text-bad';
    if (status >= 400) return 'text-warn';
    if (status >= 300) return 'text-info';
    return 'text-ok';
}

/** The colour of a log or console line's level. */
export function levelTone(level: string): string {
    if (level === 'error' || level === 'ERROR') return 'text-bad';
    if (level === 'warn' || level === 'WARN') return 'text-warn';
    return '';
}

/** The line of a failed build worth showing first: the compiler's first error. */
export function firstError(message: string | null | undefined): string {
    const lines = String(message ?? '').split('\n');
    return lines.find((line) => /^error|panicked|Error:/.test(line.trim())) ?? lines.find((line) => line.trim()) ?? '';
}

export function isProblem(entry: Entry): boolean {
    switch (entry.kind) {
        case 'request':
            return entry.status >= 400;
        case 'native_call':
            return Boolean(entry.error);
        case 'log':
            return entry.level === 'ERROR';
        case 'console':
            return entry.level === 'error';
        case 'server':
            return entry.state === 'failed';
        default:
            return false;
    }
}

export interface Problem {
    tone: 'warn' | 'bad';
    title: string;
    text: string;
}

/** Plain explanations for the problems seen most, with what to do. */
export function problems(entries: Entry[]): Problem[] {
    const found: Problem[] = [];
    const lastBuild = entries.filter((entry) => entry.kind === 'server').pop();
    if (lastBuild?.kind === 'server' && lastBuild.state === 'failed') {
        found.push({
            tone: 'bad',
            title: "The app didn't build, or stopped",
            text: `${firstError(lastBuild.message)}. Fix it and save: the app restarts by itself, and its page on the phone shows the errors meanwhile.`,
        });
    }
    const outdated = entries
        .filter((entry) => entry.kind === 'log' && entry.target === 'laranative::dev' && entry.level === 'WARN')
        .pop();
    if (outdated?.kind === 'log') {
        found.push({ tone: 'warn', title: 'LaraNative Dev on the phone needs updating', text: outdated.message });
    }
    if (entries.some((entry) => entry.kind === 'request' && entry.csrf)) {
        found.push({
            tone: 'warn',
            title: 'A form was refused for its CSRF token',
            text: "The request didn't come from the app's own pages, or the session expired. From LaraNative Dev and the app itself this shouldn't happen: check the request's details.",
        });
    }
    if (entries.some((entry) => entry.kind === 'request' && entry.status >= 500)) {
        found.push({
            tone: 'bad',
            title: 'The app answered with a server error (500)',
            text: 'Look at the Logs tab for the error, and at the request for which page it was.',
        });
    }
    if (
        entries.some(
            (entry) =>
                entry.kind === 'native_call' &&
                entry.error &&
                /isn't running in a native app|aren't available/.test(entry.error),
        )
    ) {
        found.push({
            tone: 'warn',
            title: 'Native calls had no phone to run on',
            text: 'Connect LaraNative Dev by scanning the code. Without a phone, laranative::is_available() is false and calls return Unavailable.',
        });
    }
    if (entries.some((entry) => entry.kind === 'console' && entry.level === 'error')) {
        found.push({
            tone: 'bad',
            title: 'The page on the phone had JavaScript errors',
            text: 'See the Console tab: each error has its stack.',
        });
    }
    if (entries.some((entry) => entry.kind === 'log' && entry.level === 'ERROR')) {
        found.push({ tone: 'bad', title: 'The app logged errors', text: 'See the Logs tab.' });
    }
    return found;
}
