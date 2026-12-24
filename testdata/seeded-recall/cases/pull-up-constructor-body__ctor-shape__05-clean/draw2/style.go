package draw2

type Style struct {
	Stroke string
	Width  int
	Fill   string
}

func defaultStyle() Style { return Style{Stroke: "black", Width: 1, Fill: "none"} }
