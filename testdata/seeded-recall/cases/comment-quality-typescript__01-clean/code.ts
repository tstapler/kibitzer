/**
 * Token bucket refilled continuously at `perSecond`, capped at `capacity`.
 */
export class RateLimiter {
  private tokens: number;
  private last: number;

  constructor(private capacity: number, private perSecond: number) {
    this.tokens = capacity;
    this.last = Date.now();
  }

  /** Consumes one token if available. */
  allow(now: number = Date.now()): boolean {
    const elapsed = (now - this.last) / 1000;
    this.last = now;
    this.tokens = Math.min(this.capacity, this.tokens + elapsed * this.perSecond);
    if (this.tokens < 1) return false;
    this.tokens -= 1;
    return true;
  }
}
