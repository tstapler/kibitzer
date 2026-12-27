function target(x: number): number { return x + 1; }
function helper(x: number): number { return target(x); }
export function run(): number { return helper(1); }
