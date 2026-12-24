package ui2

type Checkbox struct {
	Widget
	Checked bool
}

func NewCheckbox(id string) *Checkbox {
	c := &Checkbox{}
	c.ID = id
	c.Visible = true
	c.Enabled = true
	return c
}
