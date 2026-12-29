import { alert as sensorAlert } from "./web/program.mjs";

for (const [label, reading, expected] of [
    ["A", 16777218, true],
    ["温é😀", 16777218, true],
    ["温é😀A", 16777218, false],
    ["", 16777218, false],
    ["温é😀", 16777216, false],
    ["温é😀", Infinity, false],
    ["温é😀", -Infinity, false],
    ["温é😀", NaN, false],
]) {
    const actual = sensorAlert(label, reading);
    if (actual !== expected) {
        throw new Error(`"${label}" at ${reading}: expected ${expected}, got ${actual}`);
    }
}
