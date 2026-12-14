export interface NewTask {
  title: string;
  due?: string;
}

export interface CreatedTask {
  taskId: string;
  queued: boolean;
}

// A typed consumer of the helper-made route in the api service.
export async function createTask(task: NewTask): Promise<CreatedTask> {
  const response = await fetch("/api/v1/tasks", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(task),
  });
  const created: CreatedTask = await response.json();
  return created;
}
