package game

type Body struct {
	x, y, vx, vy, gravity, friction float64
	onGround                        bool
}

func (b *Body) Step(dt float64) { b.vy -= b.gravity * dt; b.x += b.vx * dt; b.y += b.vy * dt }
func (b *Body) Land()           { b.onGround = true; b.vy = 0 }
func (b *Body) Jump() {
	if b.onGround {
		b.vy = 5
		b.onGround = false
	}
}
func (b *Body) Slide() { b.vx *= 1 - b.friction }
