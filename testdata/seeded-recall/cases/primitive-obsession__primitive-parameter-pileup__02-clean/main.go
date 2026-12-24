package draw

type Canvas struct{ pix [][]uint32 }

type Rect struct{ X, Y, W, H int }

type Color struct{ R, G, B, A uint8 }

func (c Color) pack() uint32 {
	return uint32(c.R)<<24 | uint32(c.G)<<16 | uint32(c.B)<<8 | uint32(c.A)
}

func (c *Canvas) FillRect(r Rect, col Color) {
	p := col.pack()
	for j := r.Y; j < r.Y+r.H && j < len(c.pix); j++ {
		for i := r.X; i < r.X+r.W && i < len(c.pix[j]); i++ {
			c.pix[j][i] = p
		}
	}
}
