package ui

type FancyButton struct {
	Button
}

func NewFancy(label string, f func()) *FancyButton {
	return &FancyButton{Button{Label: label, Click: f}}
}
