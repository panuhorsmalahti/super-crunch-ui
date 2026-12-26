//! Plain data and the operations on it. Nothing here knows about the UI.

pub const COLUMNS: [&str; 4] = ["Backlog", "In progress", "Review", "Done"];

#[derive(Clone, PartialEq)]
pub struct Step {
    pub id: u32,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, PartialEq)]
pub struct Task {
    pub id: u32,
    pub column: usize,
    pub title: String,
    pub urgent: bool,
    pub tags: Vec<String>,
    pub steps: Vec<Step>,
}

#[derive(Clone, PartialEq)]
pub struct Board {
    /// In display order within each column.
    pub tasks: Vec<Task>,
    next_id: u32,
}

impl Board {
    pub fn sample() -> Self {
        let mut board = Board { tasks: Vec::new(), next_id: 1 };
        let samples: [(usize, &str, &[&str], &[(&str, bool)]); 6] = [
            (0, "Write the release notes", &["docs"], &[("Collect changes", true), ("Draft", false)]),
            (0, "Try the new font", &["design", "ui"], &[]),
            (1, "Keyboard shortcuts", &["ui"], &[("Undo and redo", true), ("Search", true), ("Help page", false)]),
            (1, "Faster startup", &["performance"], &[("Measure", true), ("Prerender", false)]),
            (2, "Import from CSV", &["data"], &[("Quoted fields", true), ("Émojis 🎉", false)]),
            (3, "Dark mode", &["design"], &[("Pick colors", true), ("Ship it", true)]),
        ];
        for (column, title, tags, steps) in samples {
            let id = board.add_task(column, title.into());
            board.with_task(id, |t| t.tags = tags.iter().map(|t| t.to_string()).collect());
            for (text, done) in steps {
                let step = board.add_step(id, text.to_string());
                board.with_step(id, step, |s| s.done = *done);
            }
        }
        board
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn with_task(&mut self, id: u32, f: impl FnOnce(&mut Task)) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            f(task);
        }
    }

    pub fn with_step(&mut self, task: u32, step: u32, f: impl FnOnce(&mut Step)) {
        self.with_task(task, |t| {
            if let Some(step) = t.steps.iter_mut().find(|s| s.id == step) {
                f(step);
            }
        });
    }

    pub fn add_task(&mut self, column: usize, title: String) -> u32 {
        let id = self.id();
        self.tasks.push(Task { id, column, title, urgent: false, tags: Vec::new(), steps: Vec::new() });
        id
    }

    pub fn add_step(&mut self, task: u32, text: String) -> u32 {
        let id = self.id();
        self.with_task(task, |t| t.steps.push(Step { id, text, done: false }));
        id
    }

    pub fn shift_column(&mut self, id: u32, by: isize) {
        self.with_task(id, |t| t.column = t.column.saturating_add_signed(by).min(COLUMNS.len() - 1));
    }

    pub fn move_to_end(&mut self, id: u32, column: usize) {
        if let Some(at) = self.tasks.iter().position(|t| t.id == id) {
            let mut task = self.tasks.remove(at);
            task.column = column;
            self.tasks.push(task);
        }
    }

    pub fn place_before(&mut self, id: u32, target: u32) {
        if id == target {
            return;
        }
        let Some(from) = self.tasks.iter().position(|t| t.id == id) else { return };
        let mut task = self.tasks.remove(from);
        match self.tasks.iter().position(|t| t.id == target) {
            Some(to) => {
                task.column = self.tasks[to].column;
                self.tasks.insert(to, task);
            }
            None => self.tasks.insert(from, task),
        }
    }

    /// Steps that are done, and all of them.
    pub fn totals(&self) -> (usize, usize) {
        let steps = || self.tasks.iter().flat_map(|t| &t.steps);
        (steps().filter(|s| s.done).count(), steps().count())
    }

    pub fn random_change(&mut self, next: &mut impl FnMut() -> u32) {
        let mut below = |n: usize| next() as usize % n.max(1);
        let count = self.tasks.len();
        let (a, b) = (below(count), below(count));
        let ids = self.tasks.get(a).zip(self.tasks.get(b)).map(|(a, b)| (a.id, b.id));
        let kind = below(10);
        match (kind, ids) {
            (0, _) if count < 60 => {
                let column = below(COLUMNS.len());
                let id = self.add_task(column, format!("Task {} <&> é🎉", below(1000)));
                self.with_task(id, |t| t.tags = ["ui", "data", "docs"][..below(4)].iter().map(|t| t.to_string()).collect());
            }
            (1, Some((a, _))) if count > 3 => self.tasks.retain(|t| t.id != a),
            (2 | 3, Some((a, b))) => self.place_before(a, b),
            (4, Some((a, _))) => self.shift_column(a, below(3) as isize - 1),
            (5, Some((a, _))) => self.with_task(a, |t| t.urgent = !t.urgent),
            (6, Some((a, _))) => {
                self.add_step(a, format!("Step {}", below(1000)));
            }
            (7, Some((a, _))) => self.with_task(a, |t| {
                let at = below(t.steps.len());
                if let Some(step) = t.steps.get_mut(at) {
                    step.done = !step.done;
                }
            }),
            (8, Some((a, _))) => self.with_task(a, |t| t.steps.reverse()),
            (9, Some((a, _))) => self.with_task(a, |t| {
                t.steps.truncate(5);
                t.title = format!("Renamed {}", below(1000));
            }),
            _ => {}
        }
    }
}
