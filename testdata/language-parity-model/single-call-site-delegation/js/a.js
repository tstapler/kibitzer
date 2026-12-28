function target(x) { return x + 1; }
function helper(x) { return target(x); }
export function run() { return helper(1); }
