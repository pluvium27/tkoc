export interface User {
  id: number;
  name: string;
}

export const greet = (user: User): string => `hi ${user.name}`;
