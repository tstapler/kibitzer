package color

type RGB struct{ R, G, B uint8 }

func (c RGB) Luma() float64 {
	return 0.2126*float64(c.R) + 0.7152*float64(c.G) + 0.0722*float64(c.B)
}

func (c RGB) Invert() RGB { return RGB{255 - c.R, 255 - c.G, 255 - c.B} }

func (c RGB) Hex() string {
	const d = "0123456789abcdef"
	return string([]byte{'#', d[c.R>>4], d[c.R&15], d[c.G>>4], d[c.G&15], d[c.B>>4], d[c.B&15]})
}
