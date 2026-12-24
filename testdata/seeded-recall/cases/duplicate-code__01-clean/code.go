package report

type Row struct {
	Status string
	Amount float64
}

type Summary struct {
	Count   int
	Skipped int
	Total   float64
	Max     float64
	Mean    float64
}

func summarize(rows []Row) Summary {
	var s Summary
	for _, r := range rows {
		if r.Status != "ok" {
			s.Skipped++
			continue
		}
		s.Count++
		s.Total += r.Amount
		if r.Amount > s.Max {
			s.Max = r.Amount
		}
	}
	if s.Count > 0 {
		s.Mean = s.Total / float64(s.Count)
	}
	return s
}

func SummarizeDaily(rows []Row) Summary {
	return summarize(rows)
}

func SummarizeWeekly(rows []Row) Summary {
	return summarize(rows)
}

func SummarizeMonthly(rows []Row) Summary {
	return summarize(rows)
}

