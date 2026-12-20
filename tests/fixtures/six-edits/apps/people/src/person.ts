export interface Person {
  id: number;
  name: string;
  email?: string;
}

export interface PeopleResponse {
  success: boolean;
  data: Person[];
  count: number;
}
