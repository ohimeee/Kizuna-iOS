plugins {
    `kotlin-dsl`
}

gradlePlugin {
    plugins {
        create("pluginsForCoolKids") {
            id = "rust"
            implementationClass = "RustPlugin"
        }
    }
}

repositories {
    google()
    mavenCentral()
}

dependencies {
    compileOnly(gradleApi())
    implementation("com.android.tools.build:gradle:9.3.1")
    // kotlin-dsl puts Gradle's embedded Kotlin plugin (2.2) on the build classpath; pin the one the
    // app compiles with (2.4, needed by kotlinx-serialization 1.12 / xmlutil 1.0 for the Mihon API).
    implementation("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    implementation("org.jetbrains.kotlin:kotlin-serialization:2.4.21")
}

