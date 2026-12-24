package ui2

type Checkbox struct {
	Widget
	Checked bool
}

func NewCheckbox(id string) *Checkbox { return &Checkbox{Widget: newWidget(id)} }
