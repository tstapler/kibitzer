package billing

type FreePlan struct{ Plan }

func (f *FreePlan) Price() int { return 0 }
