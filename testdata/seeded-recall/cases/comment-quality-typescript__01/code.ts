/**
 * A powerful, robust and blazing-fast rate limiter that seamlessly delivers
 * best-in-class, enterprise-grade throttling for modern applications.
 */
export class RateLimiter {
  private tokens: number;
  private last: number;

  constructor(private capacity: number, private perSecond: number) {
    this.tokens = capacity;
    this.last = Date.now();
  }

  /**
   * Effortlessly determines, using a cutting-edge token bucket, whether the call may proceed.
   */
  allow(now: number = Date.now()): boolean {
    const elapsed = (now - this.last) / 1000;
    this.last = now;
    this.tokens = Math.min(this.capacity, this.tokens + elapsed * this.perSecond);
    // console.log('tokens', this.tokens);
    // if (this.tokens < 0.5) this.warn();
    if (this.tokens < 1) return false;
    this.tokens -= 1;
    return true;
  }
}
