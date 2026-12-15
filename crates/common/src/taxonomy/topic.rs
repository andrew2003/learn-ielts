use super::macros::code_enum;

code_enum! {
    /// Subject of a test or a passage (F01-R23). `General` is the fallback.
    Topic {
        Education => "education",
        WorkCareers => "work_careers",
        Technology => "technology",
        Environment => "environment",
        HealthFitness => "health_fitness",
        TravelTourism => "travel_tourism",
        HousingArchitecture => "housing_architecture",
        FoodDiet => "food_diet",
        ScienceResearch => "science_research",
        HistoryCulture => "history_culture",
        ArtsMedia => "arts_media",
        Transport => "transport",
        SportsLeisure => "sports_leisure",
        BusinessEconomy => "business_economy",
        SocietyCommunity => "society_community",
        AnimalsNature => "animals_nature",
        LanguageCommunication => "language_communication",
        ShoppingMoney => "shopping_money",
        FamilyRelationships => "family_relationships",
        General => "general",
    }
}

code_enum! {
    /// Setting of a Listening part (F01-R23).
    ListeningContext {
        SocialDialogue => "social_dialogue",
        SocialMonologue => "social_monologue",
        AcademicDialogue => "academic_dialogue",
        AcademicLecture => "academic_lecture",
    }
}

code_enum! {
    /// Accent of the speakers of a Listening part (F01-R23).
    Accent {
        British => "british",
        American => "american",
        Australian => "australian",
        Other => "other",
    }
}
